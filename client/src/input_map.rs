//! Presets de esquema de input (Blender / Maya / CAD) como funciones PURAS.
//!
//! El mapeo de cada preset (LMB/MMB/RMB = botón izquierdo/medio/derecho):
//!
//! | Acción             | Blender                    | Maya                  | CAD (estilo Fusion 360) |
//! |--------------------|----------------------------|-----------------------|-------------------------|
//! | Orbit              | MMB · Alt+LMB              | Alt+LMB               | Shift+MMB               |
//! | Pan                | Shift+MMB · Alt+Shift+LMB  | Alt+MMB · Shift+MMB   | MMB                     |
//! | Zoom (rueda)       | rueda → al cursor          | rueda → al cursor     | rueda → al cursor       |
//! | Zoom (arrastre)    | —                          | Alt+RMB (vertical)    | —                       |
//! | Frame selección    | F                          | F                     | F                       |
//! | Seleccionar        | LMB (sin Alt)              | LMB (sin Alt)         | LMB (sin Alt)           |
//! | Multiselección     | Shift+LMB                  | Shift+LMB             | Shift+LMB               |
//! | Cambiar preset     | F1 / F2 / F3               | F1 / F2 / F3          | F1 / F2 / F3            |
//! | Candidato ant/sig  | PageUp / PageDown          | PageUp / PageDown     | PageUp / PageDown       |
//! | Forma domo/puente  | 1 / 2                      | 1 / 2                 | 1 / 2                   |
//! | Play/pausa anim.   | Space                      | Space                 | Space                   |
//! | Generar (VAE, red) | G                          | G                     | G                       |
//!
//! Otras teclas globales (fuera de los presets): Tab conmuta la vista 3D↔2D
//! (2.6), ←/→ recorren la trayectoria, Ctrl+Z / Ctrl+Y deshacen/rehacen (2.7),
//! PageUp/PageDown ciclan los candidatos validados del ai-service (2.8),
//! desde 3.3 `1`/`2` cargan las formas predefinidas domo/puente
//! (`presets::PredefinedShape`) y Space alterna play/pausa de la animación de
//! plegado (`fold_animation::FoldAnimation`), desde 3.5 `G` dispara una
//! petición EN VIVO de generación de candidatos al endpoint `/infer` del
//! ai-service (`app::request_inference`) — todas elegidas precisamente por no
//! colisionar con nada de lo anterior — y desde 4.4 `H` alterna el overlay de
//! ayuda con el mapa completo. Desde 4.1 `E` alterna el MODO EDITOR 2D
//! (mientras está activo, Tab se ignora) con sus teclas propias — arrastre
//! LMB dibuja, RMB borra el trazo cercano, `M`/`V` eligen la pluma
//! montaña/valle, `C` reasigna el trazo cercano, Enter construye el 3D y
//! Ctrl+Z/Y deshacen sobre el historial del sketch —, también elegidas por no
//! colisionar con el mapa global (ver `editor_ui`). Además, cada acción de
//! IA/presets tiene un
//! botón on-screen (`ui_panel::PANEL_BUTTONS`) que dispara EXACTAMENTE el
//! mismo camino que su atajo: el system consumidor funde tecla O botón y pasa
//! el resultado por el mismo predicado puro de este módulo.
//!
//! Los systems de Bevy solo construyen un [`PointerState`] con el estado real
//! de botones/modificadores y preguntan a este módulo qué acción de cámara
//! corresponde; así la semántica de cada preset es testeable headless.

use crate::presets::PredefinedShape;

/// Esquema de input activo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputPreset {
    #[default]
    Blender,
    Maya,
    Cad,
}

/// Foto instantánea de los botones del ratón y modificadores de teclado.
#[derive(Debug, Clone, Copy, Default)]
pub struct PointerState {
    pub left: bool,
    pub middle: bool,
    pub right: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

/// Acción de cámara asociada a un arrastre del ratón.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraDragAction {
    Orbit,
    Pan,
    /// Zoom por arrastre vertical (solo Maya: Alt+RMB).
    ZoomDrag,
    None,
}

/// Resuelve la acción de cámara para el preset y el estado de puntero dados.
/// Las combinaciones con más modificadores se comprueban primero para que
/// Shift+MMB no quede sombreada por MMB, etc.
pub fn drag_action(preset: InputPreset, p: PointerState) -> CameraDragAction {
    match preset {
        InputPreset::Blender => {
            if p.middle && p.shift {
                CameraDragAction::Pan
            } else if p.middle {
                CameraDragAction::Orbit
            } else if p.left && p.alt && p.shift {
                CameraDragAction::Pan
            } else if p.left && p.alt {
                CameraDragAction::Orbit
            } else {
                CameraDragAction::None
            }
        }
        InputPreset::Maya => {
            if p.alt && p.left {
                CameraDragAction::Orbit
            } else if (p.alt || p.shift) && p.middle {
                CameraDragAction::Pan
            } else if p.alt && p.right {
                CameraDragAction::ZoomDrag
            } else {
                CameraDragAction::None
            }
        }
        InputPreset::Cad => {
            if p.middle && p.shift {
                CameraDragAction::Orbit
            } else if p.middle {
                CameraDragAction::Pan
            } else {
                CameraDragAction::None
            }
        }
    }
}

/// Indica si un click izquierdo debe interpretarse como selección con este
/// preset (y no como parte de un gesto de cámara). En todos los presets la
/// selección es LMB sin Alt (Alt+LMB orbita en Blender/Maya) y sin MMB activo.
pub fn selection_click_allowed(preset: InputPreset, p: PointerState) -> bool {
    let _ = preset; // La regla es común hoy; el parámetro fija el contrato.
    p.left && !p.alt && !p.middle
}

/// Delta de índice del ciclado de candidatos (2.8): PageUp = anterior (−1),
/// PageDown = siguiente (+1). Pulsar ambas en el mismo frame se anula (0):
/// no hay dirección preferente.
pub fn candidate_cycle_delta(prev_pressed: bool, next_pressed: bool) -> isize {
    isize::from(next_pressed) - isize::from(prev_pressed)
}

/// Forma predefinida asociada a las teclas `1` (Domo) / `2` (Puente) (3.3).
/// `None` si no se pulsó ninguna, o si se pulsaron ambas en el mismo frame
/// (sin dirección preferente, igual criterio que `candidate_cycle_delta`).
pub fn predefined_shape_key(key_1_pressed: bool, key_2_pressed: bool) -> Option<PredefinedShape> {
    match (key_1_pressed, key_2_pressed) {
        (true, false) => Some(PredefinedShape::Dome),
        (false, true) => Some(PredefinedShape::Bridge),
        _ => None,
    }
}

/// Tecla `G` (Fase 3.5): dispara una nueva petición de inferencia EN VIVO al
/// ai-service SOLO si no hay ya una en curso. Puro para poder testear la
/// política de "no duplicar peticiones" (no encolar un segundo `fetch` sobre
/// uno en vuelo) sin ECS ni red de por medio.
pub fn generate_requested(key_g_pressed: bool, already_loading: bool) -> bool {
    key_g_pressed && !already_loading
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pointer(left: bool, middle: bool, right: bool, shift: bool, alt: bool) -> PointerState {
        PointerState { left, middle, right, shift, alt, ctrl: false }
    }

    /// GARANTIZA: el mapeo documentado del preset Blender (MMB orbita,
    /// Shift+MMB panea, Alt+LMB orbita, Alt+Shift+LMB panea).
    #[test]
    fn blender_mapping() {
        let p = InputPreset::Blender;
        assert_eq!(drag_action(p, pointer(false, true, false, false, false)), CameraDragAction::Orbit);
        assert_eq!(drag_action(p, pointer(false, true, false, true, false)), CameraDragAction::Pan);
        assert_eq!(drag_action(p, pointer(true, false, false, false, true)), CameraDragAction::Orbit);
        assert_eq!(drag_action(p, pointer(true, false, false, true, true)), CameraDragAction::Pan);
        assert_eq!(drag_action(p, pointer(true, false, false, false, false)), CameraDragAction::None);
    }

    /// GARANTIZA: el mapeo documentado del preset Maya (Alt+LMB orbita,
    /// Alt+MMB y Shift+MMB panean, Alt+RMB hace zoom por arrastre).
    #[test]
    fn maya_mapping() {
        let p = InputPreset::Maya;
        assert_eq!(drag_action(p, pointer(true, false, false, false, true)), CameraDragAction::Orbit);
        assert_eq!(drag_action(p, pointer(false, true, false, false, true)), CameraDragAction::Pan);
        assert_eq!(drag_action(p, pointer(false, true, false, true, false)), CameraDragAction::Pan);
        assert_eq!(drag_action(p, pointer(false, false, true, false, true)), CameraDragAction::ZoomDrag);
        assert_eq!(drag_action(p, pointer(false, true, false, false, false)), CameraDragAction::None);
    }

    /// GARANTIZA: el mapeo documentado del preset CAD estilo Fusion 360
    /// (MMB panea, Shift+MMB orbita).
    #[test]
    fn cad_mapping() {
        let p = InputPreset::Cad;
        assert_eq!(drag_action(p, pointer(false, true, false, false, false)), CameraDragAction::Pan);
        assert_eq!(drag_action(p, pointer(false, true, false, true, false)), CameraDragAction::Orbit);
        assert_eq!(drag_action(p, pointer(true, false, false, false, false)), CameraDragAction::None);
    }

    /// GARANTIZA: el ciclado de candidatos es puro y sin dirección preferente
    /// (PageDown avanza, PageUp retrocede, ambas a la vez se anulan).
    #[test]
    fn candidate_cycle_delta_mapping() {
        assert_eq!(candidate_cycle_delta(false, false), 0);
        assert_eq!(candidate_cycle_delta(false, true), 1);
        assert_eq!(candidate_cycle_delta(true, false), -1);
        assert_eq!(candidate_cycle_delta(true, true), 0, "ambas teclas se anulan");
    }

    /// GARANTIZA (3.3): la tecla `1` selecciona el Domo, `2` el Puente, sin
    /// pulsación es `None`, y pulsar ambas en el mismo frame también lo es
    /// (sin dirección preferente, mismo criterio que el ciclado de candidatos).
    #[test]
    fn predefined_shape_key_mapping() {
        assert_eq!(predefined_shape_key(false, false), None);
        assert_eq!(predefined_shape_key(true, false), Some(PredefinedShape::Dome));
        assert_eq!(predefined_shape_key(false, true), Some(PredefinedShape::Bridge));
        assert_eq!(predefined_shape_key(true, true), None, "ambas teclas a la vez se anulan");
    }

    /// GARANTIZA (3.5): `G` dispara la petición si no hay ninguna en curso;
    /// si ya hay una `Loading`, `G` es no-op (no se encola un segundo
    /// `fetch` sobre uno en vuelo); sin pulsación tampoco dispara nada.
    #[test]
    fn generate_requested_blocks_while_already_loading() {
        assert!(generate_requested(true, false), "G libre debe disparar la petición");
        assert!(!generate_requested(true, true), "G con una petición en curso es no-op");
        assert!(!generate_requested(false, false), "sin pulsación no hay petición");
        assert!(!generate_requested(false, true), "sin pulsación no hay petición, en curso o no");
    }

    /// GARANTIZA: un click izquierdo "limpio" nunca es acción de cámara en
    /// ningún preset (la selección y la cámara no compiten), y Alt+LMB o un
    /// LMB durante un gesto con MMB NO seleccionan.
    #[test]
    fn selection_click_never_conflicts_with_camera() {
        for preset in [InputPreset::Blender, InputPreset::Maya, InputPreset::Cad] {
            let plain_left = pointer(true, false, false, false, false);
            assert_eq!(drag_action(preset, plain_left), CameraDragAction::None);
            assert!(selection_click_allowed(preset, plain_left));
            // Shift+LMB (multiselección) tampoco es cámara.
            let shift_left = pointer(true, false, false, true, false);
            assert_eq!(drag_action(preset, shift_left), CameraDragAction::None);
            assert!(selection_click_allowed(preset, shift_left));
            // Alt+LMB y LMB+MMB no deben seleccionar.
            assert!(!selection_click_allowed(preset, pointer(true, false, false, false, true)));
            assert!(!selection_click_allowed(preset, pointer(true, true, false, false, false)));
        }
    }
}
