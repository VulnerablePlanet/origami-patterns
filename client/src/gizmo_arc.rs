//! Gizmo de rotación RESTRINGIDO al eje de la bisagra (Fase 2.3).
//!
//! Con una crease seleccionada se muestra un anillo cuyo eje es la dirección
//! de la crease en el estado 3D ACTUAL. Arrastrar sobre el anillo produce un
//! cambio deseado del ángulo diédrico de esa crease, que se materializa vía
//! LOOKUP INVERSO en la trayectoria 1-GDL ya resuelta por `bar_hinge_solve`
//! (con interpolación entre frames).
//!
//! DECISIÓN DE DISEÑO (lookup inverso vs proyección): el mecanismo del MVP es
//! 1-GDL, así que la trayectoria validada de Fase 0 YA parametriza todo el
//! subespacio de configuraciones válidas. Buscar la posición de la trayectoria
//! cuyo ángulo de la crease mejor aproxima el objetivo es exacto (los frames
//! satisfacen cierre de lazos < 1e-9), barato (O(frames)) y robusto. Usar
//! `project_to_valid_configuration` sería un rodeo: habría que convertir el
//! objetivo ANGULAR en un delta POSICIONAL de algún vértice, proyectarlo y
//! esperar que el ángulo resultante se acerque al objetivo. La proyección
//! queda para el drag de vértices (2.4), donde el input SÍ es posicional.
//! NUNCA se aplican rotaciones libres a transforms.
//!
//! Puro: sin ECS ni ventana, testeable headless.

use crate::picking::{ray_segment_distance, PickRay};
use bevy::math::Vec3;
use engine::fold_state::FoldFrame;

// ---------------------------------------------------------------------------
// Geometría del anillo
// ---------------------------------------------------------------------------

/// Anillo de rotación alrededor de una bisagra: centrado en el punto medio de
/// la crease, en el plano perpendicular a su dirección actual.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HingeArc {
    pub center: Vec3,
    /// Dirección unitaria de la crease (v0 → v1) en coordenadas de render.
    pub axis: Vec3,
    pub radius: f32,
}

/// Construye el anillo de una crease a partir de sus extremos 3D actuales.
/// `None` si la crease es degenerada (extremos coincidentes).
pub fn hinge_arc(p0: Vec3, p1: Vec3, radius: f32) -> Option<HingeArc> {
    let axis = (p1 - p0).try_normalize()?;
    Some(HingeArc { center: (p0 + p1) * 0.5, axis, radius })
}

/// Puntos del anillo (polilínea CERRADA: el último repite el primero), listos
/// para `gizmos.linestrip`. Base ortonormal derivada del eje.
pub fn ring_points(arc: &HingeArc, segments: usize) -> Vec<Vec3> {
    let u = arc.axis.any_orthonormal_vector();
    let v = arc.axis.cross(u);
    (0..=segments)
        .map(|i| {
            let theta = std::f32::consts::TAU * i as f32 / segments as f32;
            arc.center + (u * theta.cos() + v * theta.sin()) * arc.radius
        })
        .collect()
}

/// Intersección rayo-plano (plano por `center` con normal `normal`). `None`
/// si el rayo es paralelo al plano o el impacto queda detrás del origen.
pub fn ray_plane_hit(ray: &PickRay, center: Vec3, normal: Vec3) -> Option<Vec3> {
    const EPS: f32 = 1e-6;
    let denom = ray.dir.dot(normal);
    if denom.abs() < EPS {
        return None;
    }
    let t = (center - ray.origin).dot(normal) / denom;
    (t > 0.0).then(|| ray.origin + ray.dir * t)
}

/// Distancia mínima del rayo a la polilínea del anillo (para el hit-test de
/// captura del gizmo). Robusta incluso con el plano del anillo de canto.
pub fn ring_pick_distance(ray: &PickRay, arc: &HingeArc, segments: usize) -> f32 {
    let pts = ring_points(arc, segments);
    pts.windows(2)
        .map(|w| ray_segment_distance(ray, w[0], w[1]).0)
        .fold(f32::INFINITY, f32::min)
}

/// Ángulo FIRMADO (regla de la mano derecha alrededor de `axis`) recorrido al
/// pasar del punto `from` al punto `to`, vistos desde `center`. Ambos puntos se
/// proyectan primero al plano del anillo (los offsets axiales no contribuyen).
/// Es el mapeo arrastre → δángulo del gizmo.
pub fn drag_delta_angle(axis: Vec3, center: Vec3, from: Vec3, to: Vec3) -> f32 {
    const EPS: f32 = 1e-12;
    let project = |p: Vec3| {
        let r = p - center;
        r - axis * r.dot(axis)
    };
    let a = project(from);
    let b = project(to);
    if a.length_squared() < EPS || b.length_squared() < EPS {
        return 0.0;
    }
    a.cross(b).dot(axis).atan2(a.dot(b))
}

// ---------------------------------------------------------------------------
// Lookup inverso en la trayectoria 1-GDL
// ---------------------------------------------------------------------------

/// Posición fraccional de la trayectoria cuyo ángulo de la crease `crease`
/// mejor aproxima `target`, con interpolación lineal dentro de cada segmento.
/// Para una trayectoria monótona en esa crease (el caso del solver de
/// continuación) es el inverso exacto de la interpolación; los objetivos fuera
/// de rango saturan en los extremos. Empates → la posición más temprana.
pub fn position_for_crease_angle(frames: &[FoldFrame], crease: usize, target: f64) -> f64 {
    let mut best_pos = 0.0;
    let mut best_err = f64::INFINITY;
    for (i, pair) in frames.iter().enumerate() {
        let a = pair.state.fold_angles[crease];
        let err = (a - target).abs();
        if err < best_err {
            best_err = err;
            best_pos = i as f64;
        }
        if let Some(next) = frames.get(i + 1) {
            let b = next.state.fold_angles[crease];
            let span = b - a;
            if span.abs() > 1e-15 {
                let t = ((target - a) / span).clamp(0.0, 1.0);
                if t > 0.0 && t < 1.0 {
                    let e = (a + span * t - target).abs();
                    if e < best_err {
                        best_err = e;
                        best_pos = i as f64 + t;
                    }
                }
            }
        }
    }
    best_pos
}

/// Rango `[min, max]` del ángulo de la crease a lo largo de la trayectoria
/// (para acotar el objetivo acumulado durante el arrastre del gizmo).
pub fn crease_angle_range(frames: &[FoldFrame], crease: usize) -> (f64, f64) {
    frames.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), f| {
        let a = f.state.fold_angles[crease];
        (lo.min(a), hi.max(a))
    })
}

/// Signo de la dirección de plegado de la crease a lo largo de la trayectoria
/// (+1 si su ángulo crece de principio a fin — valle —, −1 si decrece —
/// montaña). Convención del gesto: arrastrar en sentido antihorario alrededor
/// del eje (regla de la mano derecha, coordenadas de render) SIEMPRE pliega
/// hacia delante, independientemente de la asignación montaña/valle.
pub fn fold_direction_sign(frames: &[FoldFrame], crease: usize) -> f64 {
    let first = frames.first().map_or(0.0, |f| f.state.fold_angles[crease]);
    let last = frames.last().map_or(0.0, |f| f.state.fold_angles[crease]);
    if last >= first {
        1.0
    } else {
        -1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold_fraction::interpolate_fold_angles;
    use crate::fold_model::{FoldModel, MIURA_3X3_JSON};
    use bevy::math::Quat;
    use engine::fold_state::FoldState;

    const EPS: f32 = 1e-5;

    /// GARANTIZA: el anillo queda centrado en el punto medio de la crease, con
    /// eje unitario a lo largo de ella; todos sus puntos están a distancia
    /// `radius` del centro y en el plano perpendicular al eje; la polilínea
    /// cierra; una crease degenerada no produce anillo.
    #[test]
    fn ring_geometry_is_perpendicular_circle() {
        let p0 = Vec3::new(1.0, 2.0, 3.0);
        let p1 = Vec3::new(4.0, 2.0, -1.0);
        let arc = hinge_arc(p0, p1, 0.5).expect("crease no degenerada");
        assert!((arc.center - (p0 + p1) * 0.5).length() < EPS);
        assert!((arc.axis - (p1 - p0).normalize()).length() < EPS);
        let pts = ring_points(&arc, 32);
        assert_eq!(pts.len(), 33);
        assert!((pts[0] - pts[32]).length() < EPS, "la polilínea debe cerrar");
        for p in &pts {
            let r = *p - arc.center;
            assert!((r.length() - 0.5).abs() < EPS, "radio constante");
            assert!(r.dot(arc.axis).abs() < EPS, "en el plano ⊥ al eje");
        }
        assert!(hinge_arc(p0, p0, 0.5).is_none(), "degenerada → None");
    }

    /// GARANTIZA: el mapeo arrastre→δángulo devuelve EXACTAMENTE el ángulo
    /// girado alrededor del eje, con signo de mano derecha: +φ al girar en
    /// sentido positivo, −φ al girar en el opuesto, signo invertido si se
    /// invierte el eje, y los offsets AXIALES del punto no contribuyen.
    #[test]
    fn drag_delta_angle_sign_and_magnitude() {
        let axis = Vec3::new(0.0, 1.0, 0.0);
        let center = Vec3::new(2.0, -1.0, 0.5);
        let from = center + Vec3::new(0.7, 0.0, 0.0);
        for phi in [0.3f32, 1.2, -0.8] {
            let to = center + Quat::from_axis_angle(axis, phi) * Vec3::new(0.7, 0.0, 0.0);
            let got = drag_delta_angle(axis, center, from, to);
            assert!((got - phi).abs() < EPS, "esperado {phi}, obtenido {got}");
            // Eje invertido ⇒ signo invertido.
            let flipped = drag_delta_angle(-axis, center, from, to);
            assert!((flipped + phi).abs() < EPS);
            // Un offset a lo largo del eje no altera el ángulo (proyección).
            let got_off = drag_delta_angle(axis, center, from + axis * 3.0, to - axis * 1.5);
            assert!((got_off - phi).abs() < EPS);
        }
    }

    /// GARANTIZA: la intersección rayo-plano devuelve el punto correcto y los
    /// casos degenerados (rayo paralelo, plano detrás) devuelven `None`.
    #[test]
    fn ray_plane_hit_basic_and_degenerate() {
        let center = Vec3::new(0.0, 2.0, 0.0);
        let normal = Vec3::Y;
        let ray = PickRay { origin: Vec3::new(1.0, 5.0, 1.0), dir: -Vec3::Y };
        let hit = ray_plane_hit(&ray, center, normal).expect("debe impactar");
        assert!((hit - Vec3::new(1.0, 2.0, 1.0)).length() < EPS);
        // Paralelo al plano.
        let parallel = PickRay { origin: Vec3::ZERO, dir: Vec3::X };
        assert!(ray_plane_hit(&parallel, center, normal).is_none());
        // Plano detrás del origen del rayo.
        let behind = PickRay { origin: Vec3::new(0.0, 5.0, 0.0), dir: Vec3::Y };
        assert!(ray_plane_hit(&behind, center, normal).is_none());
    }

    /// GARANTIZA: el hit-test del anillo distingue un rayo que roza el anillo
    /// (distancia ≈ 0) de uno que pasa por su centro (distancia ≈ radio).
    #[test]
    fn ring_pick_distance_discriminates() {
        let arc = HingeArc { center: Vec3::ZERO, axis: Vec3::Y, radius: 1.0 };
        let on_ring = PickRay { origin: Vec3::new(1.0, 5.0, 0.0), dir: -Vec3::Y };
        assert!(ring_pick_distance(&on_ring, &arc, 64) < 5e-3);
        let through_center = PickRay { origin: Vec3::new(0.0, 5.0, 0.0), dir: -Vec3::Y };
        let d = ring_pick_distance(&through_center, &arc, 64);
        assert!((d - 1.0).abs() < 5e-3, "por el centro la distancia es ≈ radio: {d}");
    }

    /// Trayectoria sintética monótona decreciente en la crease 0.
    fn synthetic_frames() -> Vec<FoldFrame> {
        [0.0, -0.5, -1.0, -1.5]
            .iter()
            .map(|&a| FoldFrame {
                state: FoldState { fold_angles: vec![a] },
                positions: Vec::new(),
            })
            .collect()
    }

    /// GARANTIZA: en una trayectoria monótona el lookup inverso es el inverso
    /// exacto de la interpolación (también con ángulos DECRECIENTES) y satura
    /// fuera de rango.
    #[test]
    fn inverse_lookup_inverts_interpolation() {
        let f = synthetic_frames();
        assert!((position_for_crease_angle(&f, 0, -0.75) - 1.5).abs() < 1e-12);
        assert!((position_for_crease_angle(&f, 0, 0.0) - 0.0).abs() < 1e-12);
        assert!((position_for_crease_angle(&f, 0, -1.5) - 3.0).abs() < 1e-12);
        assert_eq!(position_for_crease_angle(&f, 0, 7.0), 0.0, "satura al inicio");
        assert_eq!(position_for_crease_angle(&f, 0, -9.0), 3.0, "satura al final");
        assert_eq!(crease_angle_range(&f, 0), (-1.5, 0.0));
        assert_eq!(fold_direction_sign(&f, 0), -1.0);
    }

    /// GARANTIZA (engine real, fixture Miura 3×3): el lookup inverso sobre la
    /// crease conductora es MONÓTONO — objetivos angulares que avanzan hacia el
    /// target producen posiciones no decrecientes — y round-trip: interpolar en
    /// la posición devuelta recupera el ángulo objetivo (dentro del rango).
    #[test]
    fn inverse_lookup_is_monotone_on_miura_trajectory() {
        let model = FoldModel::from_json(MIURA_3X3_JSON).expect("el fixture debe resolver");
        let frames = &model.trajectory.frames;
        let crease = model.driving_crease();
        let first = frames[0].state.fold_angles[crease];
        let last = frames[frames.len() - 1].state.fold_angles[crease];
        assert!((first - last).abs() > 0.5, "la crease conductora recorre un rango amplio");

        let mut prev_pos = -1.0f64;
        for k in 0..=20 {
            let target = first + (last - first) * k as f64 / 20.0;
            let pos = position_for_crease_angle(frames, crease, target);
            assert!(pos >= prev_pos - 1e-9, "posición no monótona: {prev_pos} → {pos}");
            prev_pos = pos;
            let angles = interpolate_fold_angles(frames, pos);
            assert!(
                (angles[crease] - target).abs() < 1e-9,
                "round-trip ángulo↔posición: objetivo {target}, obtenido {}",
                angles[crease]
            );
        }
    }
}
