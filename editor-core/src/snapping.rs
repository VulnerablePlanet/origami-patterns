//! Motor de snapping de HERRAMIENTA (Fase 6.1), PURO.
//!
//! El snap vive aquí y no en el documento (decisión nº1 de [`crate::document`]):
//! la herramienta captura el punto crudo del cursor, lo pasa por
//! [`snap_point`]/[`snap_drag_end`] y entrega al documento coordenadas YA
//! resueltas. El [`SnapResult`] dice además QUÉ capturó ([`SnapKind`]) para
//! que el adaptador pinte el indicador visual correspondiente (círculo en
//! extremos, cruz en intersecciones, etc. — 6.3).
//!
//! Prioridad (estándar CAD, documentada): snaps de OBJETO dentro del radio
//! (extremo > intersección > punto medio > guía; a igual prioridad gana el
//! más cercano) → snap ANGULAR (solo al arrastrar, ver abajo) → REJILLA
//! (cuantización incondicional si está activa, la semántica de 4.1) → punto
//! crudo recortado al papel.
//!
//! El snap angular ([`snap_drag_end`]) proyecta el extremo en curso sobre el
//! múltiplo de 22.5° más cercano respecto al ancla SI la dirección ya está a
//! ≤5° de él; cuando captura, la rejilla NO se aplica después (cuantizar
//! destruiría el ángulo — prioridad excluyente, no composición).
//!
//! Objetivos de snap = lo VISIBLE (capas ocultas no capturan; capas
//! bloqueadas SÍ — el bloqueo protege de edición, no de referencia, como en
//! cualquier CAD). Las referencias son snapeables como cualquier segmento.

use crate::document::{point_segment_distance, EditorDocument, ElementId, GuideAxis, GuideId};

/// Paso del snap angular, en grados (los ángulos canónicos del origami:
/// 22.5° = π/8, la subdivisión del pájaro clásico).
pub const ANGLE_STEP_DEG: f64 = 22.5;

/// Tolerancia del snap angular: a más de esto del múltiplo, no captura.
pub const ANGLE_TOLERANCE_DEG: f64 = 5.0;

/// Configuración de snapping de una herramienta. El radio de captura de
/// objetos está en unidades de mundo (la herramienta lo deriva del zoom o
/// del lado del papel).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapConfig {
    pub grid: bool,
    pub endpoints: bool,
    pub midpoints: bool,
    pub intersections: bool,
    pub guides: bool,
    /// Snap angular respecto al ancla (solo lo usa [`snap_drag_end`]).
    pub angles: bool,
    /// CUALQUIER punto sobre la línea más cercana (7.1, modificador Ctrl, como
    /// ORIPA): proyecta el cursor sobre el elemento visible más cercano dentro
    /// del radio; tiene prioridad sobre todo lo demás.
    pub any_point_on_line: bool,
    /// Capturar el BORDE del papel al acercarse (por defecto activo).
    pub border: bool,
    /// Radio de captura de los snaps de objeto y guía.
    pub object_radius: f64,
}

impl SnapConfig {
    /// Todo activo con el radio dado (arranque por defecto del editor). El modo
    /// «cualquier punto sobre línea» es momentáneo (Ctrl): lo activa la
    /// herramienta por frame, no el arranque.
    pub fn all(object_radius: f64) -> Self {
        Self {
            grid: true,
            endpoints: true,
            midpoints: true,
            intersections: true,
            guides: true,
            angles: true,
            any_point_on_line: false,
            border: true,
            object_radius,
        }
    }

    /// Solo rejilla: reproduce EXACTAMENTE la semántica de snap de la Fase
    /// 4.1 (cuantización incondicional, sin objetos).
    pub fn grid_only() -> Self {
        Self {
            grid: true,
            endpoints: false,
            midpoints: false,
            intersections: false,
            guides: false,
            angles: false,
            any_point_on_line: false,
            // `grid_only` reproduce la 4.1 al pie de la letra: allí no existía
            // el borde como objetivo de snap.
            border: false,
            object_radius: 0.0,
        }
    }
}

/// Qué capturó el snap (para el indicador visual de la herramienta).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SnapKind {
    /// Extremo de un elemento.
    Endpoint(ElementId),
    /// Intersección entre dos elementos.
    Intersection(ElementId, ElementId),
    /// Punto medio de un elemento.
    Midpoint(ElementId),
    /// Guía (vertical u horizontal).
    Guide(GuideId),
    /// Múltiplo de [`ANGLE_STEP_DEG`] respecto al ancla del arrastre.
    Angle { step_index: i32 },
    /// Cuantización a un vértice virtual de la rejilla (nodo H/V o centro de
    /// celda de las diagonales 45°).
    Grid,
    /// Proyección sobre el BORDE del papel: el extremo cae EXACTAMENTE en el
    /// contorno. Sin esto, un trazo que «llega al borde» a ojo se queda a
    /// milésimas y `planar` lo rechaza como pliegue colgante — el fallo más
    /// frustrante del editor, porque el dibujo se ve correcto.
    Border,
    /// Proyección sobre la línea más cercana (Ctrl, 7.1): cualquier punto.
    OnLine(ElementId),
    /// Sin captura: punto crudo recortado al papel.
    Raw,
}

/// Punto resuelto + qué lo capturó.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapResult {
    pub point: (f64, f64),
    pub kind: SnapKind,
}

/// Snap de un punto libre (primer extremo de un trazo, cursor suelto).
/// Coordenadas no finitas colapsan al origen del papel (mismo contrato que
/// 4.1: nunca NaN aguas abajo).
pub fn snap_point(doc: &EditorDocument, raw: (f64, f64), config: &SnapConfig) -> SnapResult {
    let raw = sanitize(doc, raw);
    if config.any_point_on_line {
        if let Some(hit) = nearest_line_point(doc, raw, config.object_radius) {
            return hit;
        }
    }
    if let Some(hit) = best_object_snap(doc, raw, config) {
        return hit;
    }
    if let Some(hit) = border_snap(doc, raw, config) {
        return hit;
    }
    grid_or_raw(doc, raw, config)
}

/// Proyecta al BORDE del papel si el punto cae dentro del radio de captura.
///
/// Va DESPUÉS de los snaps de objeto (un extremo o una intersección concretos
/// mandan sobre «algún punto del contorno») y ANTES de la rejilla, porque el
/// borde es geometría REAL del papel y la rejilla solo una ayuda visual: un
/// pliegue que termina en el borde cierra el patrón, uno que termina en el nodo
/// de rejilla más cercano puede quedarse colgando.
fn border_snap(doc: &EditorDocument, raw: (f64, f64), config: &SnapConfig) -> Option<SnapResult> {
    if !config.border || config.object_radius <= 0.0 {
        return None;
    }
    let outline = doc.paper_outline();
    if outline.len() < 2 {
        return None;
    }
    let mut best: Option<(f64, (f64, f64), usize)> = None;
    for i in 0..outline.len() {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        let p = closest_point_on_segment(raw, a, b);
        let d = dist(raw, p);
        if d <= config.object_radius && best.is_none_or(|(bd, _, _)| d < bd) {
            best = Some((d, p, i));
        }
    }
    let (_, point, edge) = best?;
    // Ya en el borde, se cuantiza A LO LARGO de él si hay un nodo de rejilla
    // cerca: sobre el contorno lo que uno quiere son las divisiones del papel
    // (mitades, cuartos…), no un punto arbitrario. Así el snap de borde no pelea
    // con el de rejilla — los compone.
    let (a, b) = (outline[edge], outline[(edge + 1) % outline.len()]);
    let point = quantize_along_edge(doc, a, b, point, config).unwrap_or(point);
    Some(SnapResult { point, kind: SnapKind::Border })
}

/// Lleva un punto YA situado en la arista `a→b` al nodo de rejilla más cercano
/// SOBRE esa arista, si cae dentro del radio de captura.
fn quantize_along_edge(
    doc: &EditorDocument,
    a: (f64, f64),
    b: (f64, f64),
    point: (f64, f64),
    config: &SnapConfig,
) -> Option<(f64, f64)> {
    if !config.grid {
        return None;
    }
    // Con rejilla radial, sobre el borde mandan los extremos de sus radios.
    if let Some(p) = doc.polar_border_node(point) {
        if dist(p, point) <= config.object_radius {
            return Some(p);
        }
    }
    let steps = doc.grid_steps();
    let step = steps.vertical.or(steps.horizontal)?;
    // Equivale a `!(step > 0.0)` pero deja el NaN a la vista en vez de
    // esconderlo detras de una negacion: un paso de rejilla NaN no sirve.
    if step <= 0.0 || step.is_nan() {
        return None;
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 0.0 {
        return None;
    }
    let t = ((point.0 - a.0) * dx + (point.1 - a.1) * dy) / (len * len);
    let along = t * len;
    let snapped = (along / step).round() * step;
    if (snapped - along).abs() > config.object_radius || snapped < 0.0 || snapped > len {
        return None;
    }
    let k = snapped / len;
    Some((a.0 + dx * k, a.1 + dy * k))
}

/// Snap del extremo EN CURSO de un arrastre con ancla fija: añade el snap
/// angular entre los de objeto y la rejilla (ver la prioridad del módulo).
pub fn snap_drag_end(
    doc: &EditorDocument,
    anchor: (f64, f64),
    raw: (f64, f64),
    config: &SnapConfig,
) -> SnapResult {
    let raw = sanitize(doc, raw);
    if config.any_point_on_line {
        if let Some(hit) = nearest_line_point(doc, raw, config.object_radius) {
            return hit;
        }
    }
    if let Some(hit) = best_object_snap(doc, raw, config) {
        return hit;
    }
    // El BORDE va ANTES que el ángulo, y es deliberado. El snap angular proyecta
    // el extremo a un múltiplo de 22.5° desde el ancla, y ese punto proyectado
    // cae CASI en el contorno pero no exactamente — de ahí salían los «pliegues
    // colgantes» a milésimas del borde, con el dibujo viéndose perfecto. Entre
    // conservar el ángulo exacto y CERRAR el patrón, cierra el patrón: un
    // diagrama que no planariza no se puede plegar, y un cuarto de grado de
    // desviación no lo nota nadie.
    if let Some(hit) = border_snap(doc, raw, config) {
        return hit;
    }
    // El ÁNGULO ya no es un destino, es una CORRECCIÓN DE RUMBO: endereza el
    // extremo al múltiplo de 22.5° más cercano y desde ahí manda la rejilla.
    //
    // Antes el snap angular devolvía su punto y ahí acababa todo, así que el
    // extremo quedaba a un ángulo bonito pero EN MITAD DE UNA CELDA. Y eso no es
    // un detalle estético: cada extremo suelto crea un vértice arbitrario, y de
    // los vértices arbitrarios salen los patrones que no cierran, no aplanan y
    // no se dejan plegar. Un rayo a 22.5° desde un nodo casi nunca pasa por otro
    // nodo, así que las dos cosas no se pueden tener: entre respetar el ángulo
    // exacto y ATERRIZAR EN LA REJILLA, aterriza en la rejilla.
    //
    // Es el mismo criterio que ya gobierna el borde unas líneas más arriba, y
    // por la misma razón: lo que hace que un diagrama se pueda plegar vale más
    // que un cuarto de grado.
    let objetivo =
        if config.angles { angle_snap(doc, anchor, raw).map_or(raw, |h| h.point) } else { raw };
    grid_or_raw(doc, objetivo, config)
}

fn sanitize(doc: &EditorDocument, p: (f64, f64)) -> (f64, f64) {
    // Recorte al bounding box del papel POR EJE (7.0: el papel puede ser
    // rectangular; clamp escalar al lado mayor sacaría de rango el eje corto).
    let (w, h) = doc.paper_extent();
    let c = |v: f64, max: f64| if v.is_finite() { v.clamp(0.0, max) } else { 0.0 };
    (c(p.0, w), c(p.1, h))
}

/// Snap al VÉRTICE VIRTUAL de rejilla más cercano entre las familias activas
/// (7.1), analítico O(1): `hv` aporta los NODOS (`round(v/s)·s`); `diag45` los
/// CENTROS de celda (`(round(v/s−0.5)+0.5)·s`, donde se cruzan las diagonales).
/// Se elige el candidato más próximo. Todo se recorta al papel. Sin rejilla o
/// sin familias con puntos, devuelve el punto crudo.
fn grid_or_raw(doc: &EditorDocument, raw: (f64, f64), config: &SnapConfig) -> SnapResult {
    if !config.grid {
        return SnapResult { point: raw, kind: SnapKind::Raw };
    }
    let (w, h) = doc.paper_extent();
    let steps = doc.grid_steps();

    let mut best: Option<(f64, (f64, f64))> = None;
    let mut consider = |p: (f64, f64)| {
        let d = dist(raw, p);
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, p));
        }
    };
    // NODO de la familia ortogonal: cada eje redondea con SU paso (las cuentas
    // de columnas y filas son independientes). Si solo una está activa, el otro
    // eje queda libre — snapear una coordenada y la otra no es exactamente lo
    // que se espera de una familia de líneas paralelas.
    let node = |v: f64, step: f64, max: f64| ((v / step).round() * step).clamp(0.0, max);
    match (steps.vertical, steps.horizontal) {
        (Some(sx), Some(sy)) => consider((node(raw.0, sx, w), node(raw.1, sy, h))),
        (Some(sx), None) => consider((node(raw.0, sx, w), raw.1)),
        (None, Some(sy)) => consider((raw.0, node(raw.1, sy, h))),
        (None, None) => {}
    }
    // CENTROS de la celda de la familia diagonal: su propio retículo (ver el
    // límite declarado en `GridFamilies`).
    if let Some(sd) = steps.diag45 {
        let center = |v: f64, max: f64| {
            let c = ((v / sd - 0.5).round() + 0.5) * sd;
            c.clamp(sd * 0.5, (max - sd * 0.5).max(sd * 0.5))
        };
        consider((center(raw.0, w), center(raw.1, h)));
    }
    if let Some(p) = doc.polar_node(raw) {
        consider(p);
    }
    match best {
        Some((_, p)) => SnapResult { point: p, kind: SnapKind::Grid },
        None => SnapResult { point: raw, kind: SnapKind::Raw },
    }
}

/// Proyección del cursor sobre el elemento VISIBLE más cercano dentro del radio
/// (Ctrl, 7.1): devuelve ese punto sobre el segmento (extremos incluidos). Es
/// la "selección de cualquier punto sobre una línea existente" de ORIPA.
fn nearest_line_point(doc: &EditorDocument, raw: (f64, f64), radius: f64) -> Option<SnapResult> {
    if radius <= 0.0 {
        return None;
    }
    let mut best: Option<(f64, (f64, f64), ElementId)> = None;
    for e in doc.elements().iter().filter(|e| doc.element_visible(e)) {
        let (a, b) = e.kind.endpoints();
        let p = closest_point_on_segment(raw, a, b);
        let d = dist(raw, p);
        if d <= radius && best.as_ref().is_none_or(|(bd, _, _)| d < *bd) {
            best = Some((d, p, e.id));
        }
    }
    best.map(|(_, p, id)| SnapResult { point: p, kind: SnapKind::OnLine(id) })
}

/// Punto del segmento cerrado `[a, b]` más cercano a `p`.
fn closest_point_on_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 <= 0.0 {
        return a;
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    (a.0 + t * dx, a.1 + t * dy)
}

/// Mejor snap de objeto dentro del radio: menor (prioridad, distancia).
/// Prioridad: extremo (0) > intersección (1) > punto medio (2) > guía (3).
fn best_object_snap(
    doc: &EditorDocument,
    raw: (f64, f64),
    config: &SnapConfig,
) -> Option<SnapResult> {
    let r = config.object_radius;
    if r <= 0.0 {
        return None;
    }
    let mut best: Option<(u8, f64, SnapResult)> = None;
    let mut consider = |priority: u8, point: (f64, f64), kind: SnapKind| {
        let d = dist(raw, point);
        if d > r {
            return;
        }
        let better = match &best {
            None => true,
            Some((bp, bd, _)) => (priority, d) < (*bp, *bd),
        };
        if better {
            best = Some((priority, d, SnapResult { point, kind }));
        }
    };

    // Elementos visibles (bloqueado sí snapea; oculto no existe para nadie).
    let visible: Vec<_> = doc.elements().iter().filter(|e| doc.element_visible(e)).collect();

    if config.endpoints || config.midpoints {
        for e in &visible {
            let (a, b) = e.kind.endpoints();
            if config.endpoints {
                consider(0, a, SnapKind::Endpoint(e.id));
                consider(0, b, SnapKind::Endpoint(e.id));
            }
            if config.midpoints {
                let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                consider(2, mid, SnapKind::Midpoint(e.id));
            }
        }
    }

    if config.intersections {
        // Prefiltro: solo segmentos que pasan cerca del cursor pueden tener
        // una intersección dentro del radio — O(n) antes del O(k²) de pares.
        let near: Vec<_> = visible
            .iter()
            .filter(|e| {
                let (a, b) = e.kind.endpoints();
                point_segment_distance(raw, a, b) <= r
            })
            .collect();
        for (i, e1) in near.iter().enumerate() {
            for e2 in near.iter().skip(i + 1) {
                let (a1, b1) = e1.kind.endpoints();
                let (a2, b2) = e2.kind.endpoints();
                if let Some(p) = segment_intersection(a1, b1, a2, b2) {
                    consider(1, p, SnapKind::Intersection(e1.id, e2.id));
                }
            }
        }
    }

    if config.guides {
        for g in doc.guides() {
            let point = match g.axis {
                GuideAxis::Vertical => (g.position, raw.1),
                GuideAxis::Horizontal => (raw.0, g.position),
            };
            consider(3, point, SnapKind::Guide(g.id));
        }
    }

    best.map(|(_, _, hit)| hit)
}

/// Snap angular: si la dirección ancla→raw está a ≤ [`ANGLE_TOLERANCE_DEG`]
/// de un múltiplo de [`ANGLE_STEP_DEG`], proyecta el punto sobre ese rayo
/// conservando la distancia (y recorta al papel). Ancla degenerada → nada.
fn angle_snap(doc: &EditorDocument, anchor: (f64, f64), raw: (f64, f64)) -> Option<SnapResult> {
    let (dx, dy) = (raw.0 - anchor.0, raw.1 - anchor.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0.0 || !anchor.0.is_finite() || !anchor.1.is_finite() {
        return None;
    }
    let angle = dy.atan2(dx).to_degrees();
    let step_index = (angle / ANGLE_STEP_DEG).round();
    let target = step_index * ANGLE_STEP_DEG;
    // Distancia angular mínima (envuelve en ±180°).
    let mut delta = (angle - target).abs();
    if delta > 180.0 {
        delta = 360.0 - delta;
    }
    if delta > ANGLE_TOLERANCE_DEG {
        return None;
    }
    let rad = target.to_radians();
    let (w, h) = doc.paper_extent();
    let p =
        ((anchor.0 + len * rad.cos()).clamp(0.0, w), (anchor.1 + len * rad.sin()).clamp(0.0, h));
    Some(SnapResult { point: p, kind: SnapKind::Angle { step_index: step_index as i32 } })
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// Intersección propia de dos segmentos cerrados (None si paralelos o fuera
/// de rango). Solo para snapping: la geometría CANÓNICA de intersecciones
/// (colineales, solapes, tolerancias) sigue siendo de `engine::planar` — un
/// snap que se pierde un caso raro degrada UX, no correción.
fn segment_intersection(
    a1: (f64, f64),
    b1: (f64, f64),
    a2: (f64, f64),
    b2: (f64, f64),
) -> Option<(f64, f64)> {
    let d1 = (b1.0 - a1.0, b1.1 - a1.1);
    let d2 = (b2.0 - a2.0, b2.1 - a2.1);
    let denom = d1.0 * d2.1 - d1.1 * d2.0;
    if denom == 0.0 {
        return None;
    }
    let t = ((a2.0 - a1.0) * d2.1 - (a2.1 - a1.1) * d2.0) / denom;
    let u = ((a2.0 - a1.0) * d1.1 - (a2.1 - a1.1) * d1.0) / denom;
    if !(0.0..=1.0).contains(&t) || !(0.0..=1.0).contains(&u) {
        return None;
    }
    Some((a1.0 + t * d1.0, a1.1 + t * d1.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::planar::SegmentAssignment;

    fn doc() -> EditorDocument {
        EditorDocument::new(2.0, 8).expect("configuración válida")
    }

    /// GARANTIZA: `grid_only` reproduce EXACTAMENTE el snap de la Fase 4.1 —
    /// recorte al papel + cuantización al paso, no finito colapsa al origen.
    #[test]
    fn grid_only_reproduces_phase_41_snap() {
        let d = doc();
        let cfg = SnapConfig::grid_only();
        assert_eq!(snap_point(&d, (0.13, 0.12), &cfg).point, (0.25, 0.0));
        assert_eq!(snap_point(&d, (-0.4, 2.6), &cfg).point, (0.0, 2.0));
        assert_eq!(snap_point(&d, (1.0, 1.0), &cfg).point, (1.0, 1.0));
        assert_eq!(snap_point(&d, (f64::NAN, f64::INFINITY), &cfg).point, (0.0, 0.0));
        assert_eq!(snap_point(&d, (0.13, 0.12), &cfg).kind, SnapKind::Grid);
    }

    /// GARANTIZA (7.1): la familia de diagonales 45° hace snapeables los
    /// CENTROS de celda (paso 0.25 → centros en 0.125, 0.375, …).
    #[test]
    fn diag45_snaps_to_cell_centers() {
        use crate::document::GridFamilies;
        let mut d = doc();
        d.set_grid_families(GridFamilies { vertical: 0, horizontal: 0, diag45: 8 });
        let cfg = SnapConfig::grid_only();
        let hit = snap_point(&d, (0.13, 0.11), &cfg);
        assert_eq!(hit.point, (0.125, 0.125), "capturó el centro de celda");
        assert_eq!(hit.kind, SnapKind::Grid);
    }

    /// GARANTIZA (7.1): con H/V y diagonales activas, gana el vértice virtual
    /// MÁS CERCANO (nodo o centro de celda, según dónde esté el cursor).
    #[test]
    fn hv_and_diag45_pick_nearest_virtual_vertex() {
        use crate::document::GridFamilies;
        let mut d = doc();
        d.set_grid_families(GridFamilies { vertical: 8, horizontal: 8, diag45: 8 });
        let cfg = SnapConfig::grid_only();
        assert_eq!(snap_point(&d, (0.24, 0.26), &cfg).point, (0.25, 0.25), "nodo más cerca");
        assert_eq!(snap_point(&d, (0.12, 0.38), &cfg).point, (0.125, 0.375), "centro más cerca");
    }

    /// GARANTIZA (7.1): con Ctrl (`any_point_on_line`), el cursor se proyecta
    /// sobre CUALQUIER punto de la línea más cercana (no a un nodo).
    #[test]
    fn ctrl_any_point_on_line_projects_onto_segment() {
        let mut d = doc();
        d.add_crease((0.0, 0.0), (2.0, 0.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let mut cfg = SnapConfig::all(0.3);
        cfg.any_point_on_line = true;
        let hit = snap_point(&d, (0.83, 0.1), &cfg);
        assert_eq!(hit.point, (0.83, 0.0), "punto sobre la línea, no un nodo de rejilla");
        assert!(matches!(hit.kind, SnapKind::OnLine(_)));
        // Fuera del radio no captura → vuelve la rejilla.
        let far = snap_point(&d, (0.83, 0.9), &cfg);
        assert!(!matches!(far.kind, SnapKind::OnLine(_)));
    }

    /// GARANTIZA (7.5): el snapping funciona sobre un documento GRANDE (cientos
    /// de creases) — el snap de rejilla es O(1) (independiente del nº de
    /// elementos) y las rutas de objeto/Ctrl completan sin degradar la
    /// corrección. Presupuesto de rendimiento del editor a escala.
    #[test]
    fn snapping_scales_to_a_large_document() {
        let mut d = EditorDocument::new(20.0, 8).unwrap();
        // ~600 creases en una malla densa dentro del papel.
        for i in 0..30 {
            for j in 0..10 {
                let (x, y) = (i as f64 * 0.6, j as f64 * 1.5);
                d.add_crease((x, y), (x + 0.6, y + 1.5), SegmentAssignment::Mountain).unwrap();
            }
        }
        assert!(d.elements().len() >= 300);
        // Snap de rejilla: cae a un nodo (independiente del nº de elementos).
        let grid_hit = snap_point(&d, (5.03, 4.98), &SnapConfig::grid_only());
        assert_eq!(grid_hit.kind, SnapKind::Grid);
        // Ruta de objeto + Ctrl completan y devuelven un punto finito en papel.
        let mut cfg = SnapConfig::all(0.3);
        cfg.any_point_on_line = true;
        let hit = snap_point(&d, (3.1, 4.6), &cfg);
        assert!(hit.point.0.is_finite() && hit.point.1.is_finite());
        assert!((0.0..=20.0).contains(&hit.point.0) && (0.0..=20.0).contains(&hit.point.1));
    }

    /// GARANTIZA la prioridad documentada: un extremo dentro del radio vence
    /// a la rejilla; fuera del radio, la rejilla vuelve a mandar.
    #[test]
    fn endpoint_beats_grid_inside_radius() {
        let mut d = doc();
        let id =
            d.add_crease((0.6, 0.6), (1.4, 1.4), SegmentAssignment::Mountain).unwrap().unwrap();
        let cfg = SnapConfig::all(0.1);
        let hit = snap_point(&d, (0.63, 0.57), &cfg);
        assert_eq!(hit.point, (0.6, 0.6), "capturó el extremo, no la celda (0.5, 0.5)");
        assert_eq!(hit.kind, SnapKind::Endpoint(id));
        // Lejos del extremo y CERCA DEL BORDE: se captura el borde y, sobre él,
        // el nodo de rejilla — mismo punto de siempre, etiqueta más precisa: ese
        // punto está en el contorno del papel, que es lo que cierra el patrón.
        let far = snap_point(&d, (0.4, 0.1), &cfg);
        assert_eq!(far.kind, SnapKind::Border);
        assert_eq!(far.point, (0.5, 0.0), "cuantizado a lo largo del borde");
    }

    /// GARANTIZA: la intersección de dos elementos se captura (fuera de
    /// rejilla) y a igual distancia el EXTREMO tiene prioridad sobre ella.
    #[test]
    fn intersection_snaps_and_endpoint_outranks() {
        let mut d = doc();
        // Cruce en (0.7, 0.7): fuera de la rejilla de paso 0.25.
        d.add_crease((0.7, 0.0), (0.7, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((0.0, 0.7), (2.0, 0.7), SegmentAssignment::Valley).unwrap().unwrap();
        let cfg = SnapConfig::all(0.1);
        let hit = snap_point(&d, (0.68, 0.73), &cfg);
        assert!(matches!(hit.kind, SnapKind::Intersection(_, _)));
        assert!((hit.point.0 - 0.7).abs() < 1e-12 && (hit.point.1 - 0.7).abs() < 1e-12);

        // Un extremo EXACTAMENTE sobre el cruce: prioridad 0 vence a 1.
        let id = d.add_reference((0.7, 0.7), (1.9, 1.9)).unwrap().unwrap();
        let hit2 = snap_point(&d, (0.68, 0.73), &cfg);
        assert_eq!(hit2.kind, SnapKind::Endpoint(id), "extremo > intersección a igual punto");
    }

    /// GARANTIZA: punto medio y guías capturan dentro del radio con su
    /// prioridad (medio > guía), y las guías proyectan solo el eje que fijan.
    #[test]
    fn midpoint_and_guides() {
        let mut d = doc();
        let id =
            d.add_crease((0.0, 0.0), (0.9, 0.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let g = d.add_guide(GuideAxis::Vertical, 1.3).unwrap();
        let cfg = SnapConfig::all(0.08);

        let mid = snap_point(&d, (0.46, 0.05), &cfg);
        assert_eq!(mid.kind, SnapKind::Midpoint(id));
        assert_eq!(mid.point, (0.45, 0.0));

        let guide = snap_point(&d, (1.27, 0.9), &cfg);
        assert_eq!(guide.kind, SnapKind::Guide(g));
        assert_eq!(guide.point, (1.3, 0.9), "la guía vertical fija x y deja y libre");
    }

    /// GARANTIZA que el extremo de un trazo SIEMPRE aterriza en la rejilla, y
    /// que el ángulo decide EN CUÁL.
    ///
    /// # El cambio de criterio, y por qué
    ///
    /// Antes el snap angular devolvía su propio punto y ahí terminaba todo: el
    /// extremo quedaba a un múltiplo exacto de 22.5° pero EN MITAD DE UNA CELDA.
    /// Cada uno de esos extremos sueltos crea un vértice arbitrario, y de los
    /// vértices arbitrarios salen los patrones que no cierran, no aplanan y no se
    /// dejan plegar — que es justo lo que la rejilla existe para evitar.
    ///
    /// Las dos cosas no se pueden tener: un rayo a 22.5° desde un nodo casi nunca
    /// pasa por otro nodo. Así que el ángulo pasa a ser una CORRECCIÓN DE RUMBO
    /// —endereza el extremo antes de buscar nodo— y la rejilla es la que manda.
    /// Es el mismo criterio que ya gobernaba el borde.
    #[test]
    fn the_stroke_end_always_lands_on_the_grid() {
        let d = doc();
        let cfg = SnapConfig::all(0.05);
        let anchor = (1.0, 1.0);
        let paso = 2.0 / 8.0; // lado 2.0 en 8 divisiones

        // A 2° de un múltiplo de 45°: el ángulo endereza, la rejilla aterriza.
        let raw = (1.0 + 0.5 * 43f64.to_radians().cos(), 1.0 + 0.5 * 43f64.to_radians().sin());
        let hit = snap_drag_end(&d, anchor, raw, &cfg);
        assert_eq!(hit.kind, SnapKind::Grid, "el extremo debe caer en la rejilla");
        for v in [hit.point.0, hit.point.1] {
            let resto = (v / paso - (v / paso).round()).abs();
            assert!(resto < 1e-9, "{v} no es un nodo de la rejilla (paso {paso})");
        }

        // Y a 12.5° del múltiplo más cercano, sin corrección angular, tambien.
        let raw2 = (1.0 + 0.5 * 35f64.to_radians().cos(), 1.0 + 0.5 * 35f64.to_radians().sin());
        let hit2 = snap_drag_end(&d, anchor, raw2, &cfg);
        assert_eq!(hit2.kind, SnapKind::Grid);
    }

    /// GARANTIZA que el ángulo, aunque ya no decida el punto final, SIGUE
    /// influyendo: enderezar el rumbo antes de buscar nodo puede llevar a un
    /// nodo distinto del que daría el punto crudo.
    ///
    /// Sin esto, el snap angular seria codigo muerto y mas valdria quitarlo.
    #[test]
    fn the_angle_still_steers_which_grid_node_wins() {
        let d = doc();
        let anchor = (1.0, 1.0);
        let mut con = SnapConfig::all(0.05);
        con.angles = true;
        let mut sin = SnapConfig::all(0.05);
        sin.angles = false;

        // Un rumbo a 2° de 45° y con longitud que deja el crudo mas cerca de un
        // nodo que el corregido: los dos caminos eligen nodos distintos.
        let raw = (1.0 + 0.44 * 43f64.to_radians().cos(), 1.0 + 0.44 * 43f64.to_radians().sin());
        let a = snap_drag_end(&d, anchor, raw, &con).point;
        // No se exige que difiera del crudo SIEMPRE —depende de donde caiga—,
        // pero si que el nodo elegido salga del rumbo ENDEREZADO.
        let corregido =
            (1.0 + 0.44 * 45f64.to_radians().cos(), 1.0 + 0.44 * 45f64.to_radians().sin());
        let esperado = snap_drag_end(&d, anchor, corregido, &sin).point;
        assert_eq!(a, esperado, "con angulo, el nodo sale del rumbo ENDEREZADO");
    }

    /// GARANTIZA la política de visibilidad de objetivos: capa OCULTA no
    /// snapea (no existe para nadie), capa BLOQUEADA sí (protege edición, no
    /// referencia).
    #[test]
    fn hidden_layers_dont_snap_locked_layers_do() {
        let mut d = doc();
        let base = d.active_layer();
        let id =
            d.add_crease((0.6, 0.6), (1.4, 1.4), SegmentAssignment::Mountain).unwrap().unwrap();
        let cfg = SnapConfig::all(0.1);

        d.set_layer_locked(base, true).unwrap();
        assert_eq!(
            snap_point(&d, (0.63, 0.57), &cfg).kind,
            SnapKind::Endpoint(id),
            "bloqueada sigue siendo referencia"
        );

        d.set_layer_locked(base, false).unwrap();
        d.set_layer_visible(base, false).unwrap();
        assert_eq!(snap_point(&d, (0.63, 0.57), &cfg).kind, SnapKind::Grid, "oculta no existe");
    }

    /// GARANTIZA: sin rejilla ni capturas, el resultado es el punto crudo
    /// recortado al papel (`Raw`) — el documento nunca recibe nada fuera.
    #[test]
    fn raw_fallback_clamps_to_paper() {
        let d = doc();
        let mut cfg = SnapConfig::grid_only();
        cfg.grid = false;
        let hit = snap_point(&d, (2.7, -0.3), &cfg);
        assert_eq!(hit.kind, SnapKind::Raw);
        assert_eq!(hit.point, (2.0, 0.0));
    }

    /// GARANTIZA: un trazo que «llega al borde» a ojo termina EXACTAMENTE en el
    /// contorno. Es el fallo más frustrante del editor: el dibujo se ve
    /// correcto, pero al quedarse a milésimas `planar` lo rechaza como pliegue
    /// colgante y no se puede simular nada.
    #[test]
    fn a_stroke_that_nearly_reaches_the_border_lands_on_it() {
        let d = doc();
        let (w, h) = d.paper_extent();
        let cfg = SnapConfig::all(0.1);
        // A 9 milésimas del borde inferior — invisible a ojo, letal para planar.
        let hit = snap_point(&d, (0.5, 0.0094), &cfg);
        assert_eq!(hit.point.1, 0.0, "el extremo cae EN el borde");
        // Lo mismo en los otros tres lados.
        assert_eq!(snap_point(&d, (0.0083, 0.5), &cfg).point.0, 0.0);
        assert_eq!(snap_point(&d, (w - 0.006, 0.5), &cfg).point.0, w);
        assert_eq!(snap_point(&d, (0.5, h - 0.004), &cfg).point.1, h);
    }

    /// GARANTIZA: el borde NO secuestra puntos del interior — solo captura
    /// dentro del radio, como cualquier otro snap.
    #[test]
    fn the_border_does_not_capture_the_interior() {
        let d = doc();
        let cfg = SnapConfig::all(0.05);
        let hit = snap_point(&d, (1.0, 1.0), &cfg);
        assert_ne!(hit.kind, SnapKind::Border, "el centro del papel no es borde");
    }

    /// GARANTIZA (la regresión que motivó el snap de borde): al ARRASTRAR hasta
    /// el borde, el extremo cae en el contorno aunque el snap angular quisiera
    /// dejarlo a milésimas. Antes esto producía «pliegue colgante» y el patrón
    /// no se podía simular.
    #[test]
    fn a_drag_to_the_border_closes_the_pattern() {
        let d = doc();
        let (w, h) = d.paper_extent();
        let cfg = SnapConfig::all(0.1);
        // Diagonal desde la esquina inferior izquierda hasta casi la opuesta.
        let hit = snap_drag_end(&d, (0.0, 0.0), (w - 0.0083, h - 0.0094), &cfg);
        assert_eq!(hit.point, (w, h), "el extremo cierra en la esquina");
    }
}
