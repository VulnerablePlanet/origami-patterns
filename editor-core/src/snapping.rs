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
    /// Radio de captura de los snaps de objeto y guía.
    pub object_radius: f64,
}

impl SnapConfig {
    /// Todo activo con el radio dado (arranque por defecto del editor).
    pub fn all(object_radius: f64) -> Self {
        Self {
            grid: true,
            endpoints: true,
            midpoints: true,
            intersections: true,
            guides: true,
            angles: true,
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
    /// Cuantización a la rejilla.
    Grid,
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
    if let Some(hit) = best_object_snap(doc, raw, config) {
        return hit;
    }
    grid_or_raw(doc, raw, config)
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
    if let Some(hit) = best_object_snap(doc, raw, config) {
        return hit;
    }
    if config.angles {
        if let Some(hit) = angle_snap(doc, anchor, raw) {
            return hit;
        }
    }
    grid_or_raw(doc, raw, config)
}

fn sanitize(doc: &EditorDocument, p: (f64, f64)) -> (f64, f64) {
    // Recorte al bounding box del papel POR EJE (7.0: el papel puede ser
    // rectangular; clamp escalar al lado mayor sacaría de rango el eje corto).
    let (w, h) = doc.paper_extent();
    let c = |v: f64, max: f64| if v.is_finite() { v.clamp(0.0, max) } else { 0.0 };
    (c(p.0, w), c(p.1, h))
}

fn grid_or_raw(doc: &EditorDocument, raw: (f64, f64), config: &SnapConfig) -> SnapResult {
    if !config.grid {
        return SnapResult { point: raw, kind: SnapKind::Raw };
    }
    let step = doc.grid_step();
    let q = |v: f64| (v / step).round() * step;
    SnapResult { point: (q(raw.0), q(raw.1)), kind: SnapKind::Grid }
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
    let visible: Vec<_> =
        doc.elements().iter().filter(|e| doc.element_visible(e)).collect();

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
    let p = (
        (anchor.0 + len * rad.cos()).clamp(0.0, w),
        (anchor.1 + len * rad.sin()).clamp(0.0, h),
    );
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

    /// GARANTIZA la prioridad documentada: un extremo dentro del radio vence
    /// a la rejilla; fuera del radio, la rejilla vuelve a mandar.
    #[test]
    fn endpoint_beats_grid_inside_radius() {
        let mut d = doc();
        let id = d.add_crease((0.6, 0.6), (1.4, 1.4), SegmentAssignment::Mountain).unwrap().unwrap();
        let cfg = SnapConfig::all(0.1);
        let hit = snap_point(&d, (0.63, 0.57), &cfg);
        assert_eq!(hit.point, (0.6, 0.6), "capturó el extremo, no la celda (0.5, 0.5)");
        assert_eq!(hit.kind, SnapKind::Endpoint(id));
        // Lejos del extremo: rejilla.
        let far = snap_point(&d, (0.4, 0.1), &cfg);
        assert_eq!(far.kind, SnapKind::Grid);
        assert_eq!(far.point, (0.5, 0.0));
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
        let id = d.add_crease((0.0, 0.0), (0.9, 0.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let g = d.add_guide(GuideAxis::Vertical, 1.3).unwrap();
        let cfg = SnapConfig::all(0.08);

        let mid = snap_point(&d, (0.46, 0.05), &cfg);
        assert_eq!(mid.kind, SnapKind::Midpoint(id));
        assert_eq!(mid.point, (0.45, 0.0));

        let guide = snap_point(&d, (1.27, 0.9), &cfg);
        assert_eq!(guide.kind, SnapKind::Guide(g));
        assert_eq!(guide.point, (1.3, 0.9), "la guía vertical fija x y deja y libre");
    }

    /// GARANTIZA el snap angular del arrastre: a ≤5° de un múltiplo de 22.5°
    /// proyecta conservando la longitud y EXCLUYE la rejilla; a más de 5°, la
    /// rejilla vuelve a aplicar. Los snaps de objeto siguen ganando.
    #[test]
    fn angle_snap_projects_and_excludes_grid() {
        let d = doc();
        let cfg = SnapConfig::all(0.05);
        let anchor = (1.0, 1.0);

        // 43° respecto al ancla: a 2° del múltiplo 45°.
        let raw = (1.0 + 0.5 * 43f64.to_radians().cos(), 1.0 + 0.5 * 43f64.to_radians().sin());
        let hit = snap_drag_end(&d, anchor, raw, &cfg);
        assert_eq!(hit.kind, SnapKind::Angle { step_index: 2 });
        let expected = (1.0 + 0.5 * 45f64.to_radians().cos(), 1.0 + 0.5 * 45f64.to_radians().sin());
        assert!((hit.point.0 - expected.0).abs() < 1e-12);
        assert!((hit.point.1 - expected.1).abs() < 1e-12);

        // 35°: a 12.5° del múltiplo más cercano (22.5° o 45°) ⇒ sin captura
        // angular; manda la rejilla.
        let raw2 = (1.0 + 0.5 * 35f64.to_radians().cos(), 1.0 + 0.5 * 35f64.to_radians().sin());
        let hit2 = snap_drag_end(&d, anchor, raw2, &cfg);
        assert_eq!(hit2.kind, SnapKind::Grid);
    }

    /// GARANTIZA la política de visibilidad de objetivos: capa OCULTA no
    /// snapea (no existe para nadie), capa BLOQUEADA sí (protege edición, no
    /// referencia).
    #[test]
    fn hidden_layers_dont_snap_locked_layers_do() {
        let mut d = doc();
        let base = d.active_layer();
        let id = d.add_crease((0.6, 0.6), (1.4, 1.4), SegmentAssignment::Mountain).unwrap().unwrap();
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
}
