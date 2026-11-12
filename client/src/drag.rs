//! Drag de vértice constraint-based por mínimos cuadrados (Fase 2.4).
//!
//! Pipeline: delta del cursor → delta 3D deseado en el plano de vista (a la
//! profundidad del vértice) → `DragRequest` → `project_to_valid_configuration`
//! del engine → adopción del `ProjectionResult.state`. PRINCIPIO NO
//! NEGOCIABLE: el mouse NUNCA mueve un vértice libremente en 3D; el delta
//! deseado se proyecta al subespacio de configuraciones válidas (mínimos
//! cuadrados sobre el núcleo del Jacobiano + Newton + frenado por colisión,
//! todo dentro del engine).
//!
//! Política de aplicación del resultado:
//! - El estado devuelto se adopta SIEMPRE (el engine garantiza residuo de lazo
//!   ≤ 1e-9 y frenado suave por colisión: nunca atraviesa paneles).
//! - `achieved_ratio` y la advertencia de colisión se devuelven como feedback
//!   de infactibilidad para la UI; NO se intenta empujar más allá del frenado
//!   (el frenado ya viene resuelto del engine; reintentar en la misma dirección
//!   es inocuo y en la dirección contraria debe seguir funcionando).
//! - El estado de partida DEBE estar sobre la variedad (el engine rechaza
//!   residuos > 1e-9): tras scrubbing interpolado hay que llamar antes a
//!   `FoldModel::ensure_exact_drag_start` (ver `fold_model`).
//!
//! Puro salvo la llamada al engine: sin ECS ni ventana, testeable headless.

use crate::fold_model::FoldModel;
use crate::picking::PickRay;
use bevy::math::Vec3;
use engine::projection::{project_to_valid_configuration, DragRequest, ProjectionConfig};
use nalgebra::Vector3;

/// Delta por debajo del cual el movimiento del cursor no dispara proyección
/// (evita inundar el solver con ruido subpíxel).
pub const MIN_DRAG_DELTA: f32 = 1e-6;

/// Desplazamiento 3D entre los impactos de dos rayos de cursor contra el plano
/// paralelo al plano de vista que pasa por `anchor` (la posición actual del
/// vértice arrastrado). `forward` es la dirección de mirada de la cámara. El
/// delta resultante vive en el plano de vista (⊥ a `forward`) y escala con la
/// profundidad del vértice, que es la semántica estándar de drag en DCC.
/// `None` si algún rayo es paralelo al plano o impacta detrás de la cámara.
pub fn view_plane_delta(
    prev: &PickRay,
    curr: &PickRay,
    anchor: Vec3,
    forward: Vec3,
) -> Option<Vec3> {
    const EPS: f32 = 1e-6;
    let point_at_depth = |ray: &PickRay| -> Option<Vec3> {
        let denom = ray.dir.dot(forward);
        if denom.abs() < EPS {
            return None;
        }
        let t = (anchor - ray.origin).dot(forward) / denom;
        (t > 0.0).then(|| ray.origin + ray.dir * t)
    };
    Some(point_at_depth(curr)? - point_at_depth(prev)?)
}

/// Convierte un delta en coordenadas de render de Bevy (Y hacia arriba) a
/// coordenadas del engine (pliegue en Z): (x, y, z) → (x, −z, y), inverso
/// exacto de `fold_model::engine_to_render` (la rotación inversa, no la misma:
/// ya no es una permutación involutiva).
pub fn render_delta_to_engine(delta: Vec3) -> Vector3<f64> {
    Vector3::new(delta.x as f64, -delta.z as f64, delta.y as f64)
}

/// Feedback de un drag proyectado, para la UI (2.4: log + gizmo simple; el
/// resaltado de caras en colisión es 2.5 y NO se implementa aquí).
#[derive(Debug, Clone, Copy)]
pub struct DragFeedback {
    /// Fracción del delta deseado efectivamente lograda, en [0, 1]
    /// (< 1 = movimiento parcialmente infactible o frenado por colisión).
    pub achieved_ratio: f64,
    /// Residuo de cierre de lazos del estado adoptado (garantizado ≤ 1e-9).
    pub loop_residual: f64,
    /// Par de caras en colisión inminente si el engine frenó el movimiento.
    pub collision: Option<(usize, usize)>,
}

/// Aplica un drag de vértice: construye el `DragRequest`, proyecta al
/// subespacio válido y adopta el estado resultante en el modelo (que
/// re-sincroniza su posición fraccional en la trayectoria). Devuelve
/// `Ok(None)` para deltas despreciables, `Err` si el engine rechaza el estado
/// de partida (no debería ocurrir tras `ensure_exact_drag_start`).
pub fn apply_vertex_drag(
    model: &mut FoldModel,
    vertex: usize,
    delta_render: Vec3,
    config: &ProjectionConfig,
) -> Result<Option<DragFeedback>, String> {
    if delta_render.length() < MIN_DRAG_DELTA {
        return Ok(None);
    }
    let request = DragRequest { vertex, desired_delta: render_delta_to_engine(delta_render) };
    let result =
        project_to_valid_configuration(&model.cp, model.current_fold_state(), &request, config)
            .map_err(|e| e.to_string())?;
    let feedback = DragFeedback {
        achieved_ratio: result.achieved_ratio,
        loop_residual: result.loop_residual,
        collision: result.collision_warning.as_ref().map(|w| w.faces),
    };
    model.adopt_projected_state(result.state);
    Ok(Some(feedback))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold_model::{FoldModel, MIURA_3X3_JSON};
    use crate::picking::ray_from_ndc;
    use bevy::math::{Mat4, Vec2};

    const EPS: f32 = 1e-4;

    /// Cámara sintética en el origen mirando −Z (world_from_view = identidad).
    fn camera() -> (Mat4, Mat4) {
        let world_from_view = Mat4::IDENTITY;
        let proj = Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 16.0 / 9.0, 0.1, 100.0);
        (world_from_view, proj)
    }

    /// GARANTIZA: el delta NDC→3D vive en el plano de vista (⊥ a la dirección
    /// de mirada) y su magnitud escala LINEALMENTE con la profundidad del
    /// vértice (el mismo gesto de cursor mueve el doble un vértice al doble de
    /// distancia, semántica estándar de drag en DCC).
    #[test]
    fn ndc_delta_lives_in_view_plane_and_scales_with_depth() {
        let (world_from_view, proj) = camera();
        let forward = Vec3::NEG_Z;
        let prev = ray_from_ndc(Vec2::new(0.0, 0.0), world_from_view, proj);
        let curr = ray_from_ndc(Vec2::new(0.12, 0.07), world_from_view, proj);

        let near_anchor = Vec3::new(0.0, 0.0, -2.0);
        let far_anchor = Vec3::new(0.0, 0.0, -4.0);
        let d_near = view_plane_delta(&prev, &curr, near_anchor, forward).expect("impacta");
        let d_far = view_plane_delta(&prev, &curr, far_anchor, forward).expect("impacta");

        assert!(d_near.length() > 1e-3, "un gesto no trivial produce delta no trivial");
        assert!(d_near.dot(forward).abs() < EPS, "el delta es ⊥ a la mirada");
        assert!(d_far.dot(forward).abs() < EPS);
        assert!(
            (d_far - d_near * 2.0).length() < EPS,
            "a doble profundidad, doble delta: {d_near} vs {d_far}"
        );
        // Rayo paralelo al plano de vista ⇒ sin delta definido.
        let sideways = PickRay { origin: Vec3::ZERO, dir: Vec3::X };
        assert!(view_plane_delta(&sideways, &curr, near_anchor, forward).is_none());
    }

    /// GARANTIZA: la conversión render→engine es (x,y,z)→(x,−z,y), inverso
    /// exacto de `engine_to_render` (round-trip identidad).
    #[test]
    fn render_engine_delta_roundtrip() {
        let d = render_delta_to_engine(Vec3::new(1.0, 2.0, 3.0));
        assert_eq!((d.x, d.y, d.z), (1.0, -3.0, 2.0));
        let back = crate::fold_model::engine_to_render(&nalgebra::Point3::new(d.x, d.y, d.z));
        assert_eq!(back, Vec3::new(1.0, 2.0, 3.0));
    }

    /// GARANTIZA (engine real, fixture Miura 3×3): aplicar un drag SIEMPRE
    /// deja un estado con residuo de lazo < 1e-9, achieved_ratio ∈ [0, 1] y la
    /// posición fraccional re-sincronizada dentro de la trayectoria — también
    /// encadenando varios drags (cada resultado es estado de partida válido
    /// del siguiente) y arrancando desde una posición interpolada tras
    /// `ensure_exact_drag_start`.
    #[test]
    fn applied_drags_always_land_on_manifold() {
        let mut model = FoldModel::from_json(MIURA_3X3_JSON).expect("el fixture debe resolver");
        let config = ProjectionConfig::default();
        let last = (model.frame_count() - 1) as f64;
        let interior_vertex = 4; // vértice interior del Miura 3×3

        // Arranque desde scrubbing interpolado: la política de inicio de drag
        // hace snap a un frame exacto (el engine rechazaría el interpolado).
        model.set_position(40.5);
        model.ensure_exact_drag_start();

        let gestures = [
            Vec3::new(0.0, 0.06, 0.0),    // levantar (plegar)
            Vec3::new(0.05, 0.0, 0.03),   // lateral en el plano de vista
            Vec3::new(-0.04, -0.05, 0.0), // deshacer en diagonal
            Vec3::new(0.0, 0.02, -0.06),  // mixto
        ];
        for delta in gestures {
            let feedback = apply_vertex_drag(&mut model, interior_vertex, delta, &config)
                .expect("el estado de partida siempre es válido en la cadena")
                .expect("delta no despreciable ⇒ hay proyección");
            assert!(
                feedback.loop_residual < 1e-9,
                "el estado adoptado DEBE cerrar los lazos: residuo {}",
                feedback.loop_residual
            );
            assert!(
                (0.0..=1.0).contains(&feedback.achieved_ratio),
                "ratio fuera de rango: {}",
                feedback.achieved_ratio
            );
            let p = model.position();
            assert!((0.0..=last).contains(&p), "posición re-sincronizada fuera de rango: {p}");
        }

        // Un delta despreciable no dispara proyección (política de ruido).
        assert!(apply_vertex_drag(&mut model, interior_vertex, Vec3::ZERO, &config)
            .unwrap()
            .is_none());
    }
}
