//! Presets de esquema de input (Blender / Maya / CAD) como funciones PURAS.
//!
//! El mapeo de cada preset (LMB/MMB/RMB = botón izquierdo/medio/derecho):
//!
//! | Acción             | Blender                    | Maya                  | CAD (estilo Fusion 360) |
//! |--------------------|----------------------------|-----------------------|-------------------------|
//! | **Orbit (3D)**     | **arrastre LMB**           | **arrastre LMB**      | **arrastre LMB**        |
//! | **Pan**            | **Shift+arrastre LMB**     | **Shift+arrastre LMB**| **Shift+arrastre LMB**  |
//! | **Pan (siempre)**  | **arrastre RMB**           | **arrastre RMB**      | **arrastre RMB**        |
//! | Orbit (preset)     | MMB · Alt+LMB              | Alt+LMB               | Shift+MMB               |
//! | Pan (preset)       | Shift+MMB · Alt+Shift+LMB  | Alt+MMB · Shift+MMB   | MMB                     |
//! | Plegar (rueda)     | rueda → pliega/despliega   | rueda → pliega/despl. | rueda → pliega/despl.   |
//! | Zoom (rueda)       | Ctrl+rueda → al cursor     | Ctrl+rueda → al cursor| Ctrl+rueda → al cursor  |
//! | Zoom (arrastre)    | —                          | Alt+RMB (vertical)    | —                       |
//! | Frame selección    | F                          | F                     | F                       |
//! | Seleccionar        | CLICK LMB (sin arrastrar)  | CLICK LMB             | CLICK LMB               |
//! | Multiselección     | Ctrl+click LMB             | Ctrl+click LMB        | Ctrl+click LMB          |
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
//! colisionar con nada de lo anterior — y desde 4.4 `?` alterna el overlay de
//! ayuda con el mapa completo (antes era `H`, hoy la herramienta Mano).
//! Desde 4.1 `E` alterna el MODO EDITOR 2D (mientras está activo, Tab se ignora) con sus teclas propias — arrastre
//! LMB dibuja, RMB borra el trazo cercano, `M`/`V` eligen la pluma
//! montaña/valle, `C` reasigna el trazo cercano, Enter construye el 3D y
//! Ctrl+Z/Y deshacen sobre el historial del sketch —, también elegidas por no
//! colisionar con el mapa global (ver `editor_ui`). Además, cada acción de
//! IA/presets tiene un
//! botón on-screen (`ui_panel::ACTION_CATALOG`) que dispara EXACTAMENTE el
//! mismo camino que su atajo: el system consumidor funde tecla O botón y pasa
//! el resultado por el mismo predicado puro de este módulo.
//!
//! Desde 4.3 el plegado es la interacción PRIMARIA de la vista 3D: la rueda
//! sin modificadores pliega/despliega el papel a lo largo de la trayectoria
//! 1-GDL (una línea de rueda = un frame, la misma unidad que ←/→; ver
//! [`fold_scroll_steps`]) y el zoom-to-cursor pasa a Ctrl+rueda en los TRES
//! presets — ninguno usaba Ctrl+rueda para otra cosa, así que la tabla de
//! arriba queda sin ambigüedad y es la referencia canónica. Si la animación
//! de plegado (Espacio) está reproduciéndose, un tick de rueda la PAUSA y el
//! control manual manda (`FoldAnimation::interrupt_for_manual_control`).
//!
//! # 5.8: el arrastre izquierdo GIRA el modelo, y no hay ningún modo que armar
//!
//! Desde 5.8 el arrastre con el botón izquierdo ORBITA en los tres presets, sin
//! tecla previa, sin modificador y sin modo. Es la interacción primaria de la
//! vista 3D: agarras el papel y lo giras hacia donde quieras. `Shift`+arrastre
//! PANEA. Ambos gestos son alcanzables con un solo botón, así que un trackpad
//! basta.
//!
//! ## Qué había antes, y por qué era un error (vale la pena que quede escrito)
//!
//! La 5.0 tenía una herramienta MANO tras la tecla `P`: un MODO que, mientras
//! estaba armado, hacía que el arrastre izquierdo PANEARA "como la manita de un
//! visor de PDF". Tenía dos fallos, y el segundo es el de fondo:
//!
//! 1. Era un MODO. Un visor 3D no pide permiso para girar el modelo.
//! 2. Hacía PAN, que es TRASLACIÓN: desliza el papel por la pantalla y lo deja
//!    visto desde el MISMO ángulo, siempre. Lo que se pedía era girarlo y verlo
//!    por todos lados, que es ORBIT.
//!
//! El error nació de tomarse la metáfora al pie de la letra. La mano de un visor
//! de PDF traslada porque un PDF **no tiene otro lado que enseñar**. Un modelo 3D
//! sí lo tiene, y ahí la metáfora se rompe: "moverlo con la mano hacia todos los
//! lados" en 3D significa GIRARLO. Se tradujo la palabra en vez de entender la
//! intención.
//!
//! ## Cómo conviven girar y seleccionar en el mismo botón: CLICK vs ARRASTRE
//!
//! El botón izquierdo hace dos cosas, y las distingue el MOVIMIENTO, no un modo:
//!
//! ```text
//!     pulsar → soltar sin mover (≤ CLICK_TRAVEL_THRESHOLD_PX)  →  SELECCIONA
//!     pulsar → mover más que eso                               →  GIRA
//! ```
//!
//! Es el estándar de cualquier visor 3D (Sketchfab, Google Earth, model-viewer),
//! y la razón de que funcione es que los dos gestos son físicamente distintos:
//! seleccionar es un toque, girar es un arrastre. La consecuencia que hay que
//! aceptar a cambio, y se acepta a propósito: **la selección ocurre al SOLTAR**,
//! no al pulsar, porque hasta que no sueltas no se sabe si el gesto fue un click
//! o un arrastre. Ver [`click_selects`].
//!
//! La multiselección se va a `Ctrl`+click porque `Shift`+arrastre pasa a ser el
//! pan. Un mismo modificador no puede significar dos cosas sobre el mismo botón.
//!
//! ## La regla de convivencia con los presets, en una frase
//!
//! **El arrastre izquierdo por defecto solo reclama lo que el preset deja
//! libre.** Si el preset ya asigna una acción a esa combinación (Alt+LMB orbita
//! en Blender y Maya, Alt+Shift+LMB panea en Blender), MANDA EL PRESET — la
//! tabla de arriba no puede volverse mentirosa. Y como resulta que el preset
//! asigna a esas variantes con Alt exactamente lo MISMO que el defecto nuevo
//! asigna sin Alt (Alt+LMB → orbit / Alt+Shift+LMB → pan), el resultado no es un
//! parche: es que el defecto y los presets coinciden. Ver [`drag_action`].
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

/// Distancia en píxeles que el puntero puede recorrer con el botón pulsado sin
/// que el gesto deje de ser un CLICK.
///
/// POR QUÉ no es cero: un click humano con ratón mueve el cursor uno o dos
/// píxeles entre pulsar y soltar, y con trackpad más. Un umbral de cero haría
/// que seleccionar fuese cuestión de pulso. POR QUÉ 5 y no 50: por encima de
/// unos pocos píxeles el giro ya es visible en pantalla, y un gesto que ya movió
/// la cámara no puede además seleccionar — sería un gesto con dos significados.
pub const CLICK_TRAVEL_THRESHOLD_PX: f32 = 5.0;

/// Resuelve la acción de cámara para el preset y el estado de puntero dados.
///
/// Regla de convivencia, en UNA frase: **el defecto solo reclama el arrastre
/// izquierdo que el preset deja libre**. Si el preset ya asigna una acción a esa
/// combinación (Alt+LMB orbita en Blender y Maya, Alt+Shift+LMB panea en
/// Blender), MANDA EL PRESET — el defecto no puede robar un gesto documentado ni
/// volver mentirosa la tabla del módulo.
///
/// Sobre el hueco libre (arrastre izquierdo sin Alt, que no es cámara en ningún
/// preset) el defecto de 5.8 pone lo que un visor 3D pone ahí: `Shift` PANEA, y
/// sin `Shift` ORBITA.
///
/// Esta función NO sabe nada del umbral de click: decide qué significa el
/// arrastre, no si hubo arrastre. Quien tiene el recorrido es el llamador, y con
/// él pregunta a [`click_selects`]. Separarlo así mantiene las dos preguntas
/// —"¿qué hace este arrastre?" y "¿esto fue un click?"— independientes y
/// testeables por separado.
pub fn drag_action(preset: InputPreset, p: PointerState) -> CameraDragAction {
    let from_preset = preset_drag_action(preset, p);
    if !matches!(from_preset, CameraDragAction::None) {
        return from_preset;
    }
    if p.left && !p.alt {
        if p.shift {
            CameraDragAction::Pan
        } else {
            CameraDragAction::Orbit
        }
    } else if p.right && !p.left && !p.middle && !p.alt {
        // El botón derecho no hacía nada en 3D: es la mano, siempre a punto.
        CameraDragAction::Pan
    } else {
        CameraDragAction::None
    }
}

/// [`drag_action`] con la herramienta MANO de la vista 3D: el arrastre izquierdo limpio, que gira,
/// pasa a mover. Todo lo demás (Alt, botón central, los presets) sigue igual.
pub fn viewer_drag(preset: InputPreset, p: PointerState, hand: bool) -> CameraDragAction {
    if hand && p.left && !p.alt && !p.middle {
        CameraDragAction::Pan
    } else {
        drag_action(preset, p)
    }
}

/// Mapeo CRUDO del preset (la tabla del doc del módulo), sin la mano.
/// Las combinaciones con más modificadores se comprueban primero para que
/// Shift+MMB no quede sombreada por MMB, etc.
fn preset_drag_action(preset: InputPreset, p: PointerState) -> CameraDragAction {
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

/// Acción asociada al movimiento de la RUEDA del ratón (Fase 4.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScrollAction {
    /// Plegar/desplegar `lines` líneas de rueda a lo largo de la trayectoria
    /// 1-GDL (positivo = plegar hacia el target, negativo = desplegar hacia
    /// el papel plano). Ver [`fold_scroll_steps`] para la conversión a frames.
    Fold(f32),
    /// Zoom-to-cursor clásico (desde 4.3, con Ctrl), con las mismas líneas
    /// firmadas de siempre (positivo acerca).
    Zoom(f32),
    /// Rueda quieta: nada que hacer.
    None,
}

/// Decide la acción de la rueda para el preset y los modificadores dados:
/// SIN Ctrl la rueda pliega/despliega (la interacción primaria del editor);
/// CON Ctrl conserva el zoom-to-cursor. La regla es común a los tres presets
/// — ninguno usaba Ctrl+rueda para otra cosa (ver la tabla del módulo) — y el
/// parámetro `preset` fija el contrato, igual que en `selection_click_allowed`.
pub fn scroll_action(preset: InputPreset, p: PointerState, lines: f32) -> ScrollAction {
    let _ = preset; // La regla es común hoy; el parámetro fija el contrato.
    if lines == 0.0 {
        ScrollAction::None
    } else if p.ctrl {
        ScrollAction::Zoom(lines)
    } else {
        ScrollAction::Fold(lines)
    }
}

/// Sensibilidad del plegado por rueda (4.3): UNA línea de rueda = UN frame de
/// la trayectoria — la MISMA unidad que las flechas ←/→ (`FoldModel::step`),
/// para que ambos caminos re-alineen igual con la rejilla de frames y el
/// clamp a los extremos sea el ya testeado. Los trackpads reportan fracciones
/// de línea: el llamador acumula y esta función convierte solo las líneas
/// COMPLETAS en pasos enteros, devolviendo el residuo pendiente para el
/// siguiente tick (así ningún desplazamiento se pierde ni se redondea doble).
pub fn fold_scroll_steps(accumulated_lines: f32) -> (isize, f32) {
    let whole = accumulated_lines.trunc();
    (whole as isize, accumulated_lines - whole)
}

/// Indica si una PULSACIÓN del botón izquierdo puede iniciar un gesto de
/// interacción con el modelo (agarrar el gizmo de una crease, el slider de
/// plegado…).
///
/// Se decide al PULSAR, y tiene que ser así: un gesto agarra un objeto concreto
/// bajo el cursor, y eso solo se sabe en el instante de pulsar. Regla común a
/// los tres presets: LMB sin Alt (Alt+LMB orbita en Blender/Maya) y sin MMB.
///
/// Por qué esto NO compite con el orbit de 5.8: si la pulsación agarra algo, el
/// gesto queda activo y el sistema de cámara se inhibe mientras dure (ver
/// `app::camera_input`, que exige `ActiveGesture::None`). Si no agarra nada, no
/// hay gesto y el arrastre es de la cámara. Un gesto, una acción.
pub fn gesture_start_allowed(preset: InputPreset, p: PointerState) -> bool {
    let _ = preset; // La regla es común hoy; el parámetro fija el contrato.
    p.left && !p.alt && !p.middle
}

/// Indica si soltar el botón izquierdo tras recorrer `travel_px` píxeles debe
/// interpretarse como una SELECCIÓN.
///
/// Es la mitad de [`drag_action`] que mira el recorrido: un toque selecciona, un
/// arrastre ya giró la cámara y no puede además seleccionar. El umbral es
/// [`CLICK_TRAVEL_THRESHOLD_PX`].
///
/// `travel_px` es el recorrido ACUMULADO desde la pulsación, no la distancia
/// entre pulsar y soltar. La diferencia importa: ir y volver al punto de partida
/// deja la distancia en ~0 pero es inequívocamente un arrastre —la cámara ya
/// giró—, y con la distancia se colaría como click, seleccionando algo que el
/// usuario nunca quiso.
///
/// Con `Alt` o con MMB no hay selección (son gestos de cámara del preset), igual
/// que antes de 5.8. La MULTISELECCIÓN es `Ctrl`+click, no `Shift`+click:
/// `Shift`+arrastre pasó a ser el pan y un modificador no puede significar dos
/// cosas sobre el mismo botón.
pub fn click_selects(preset: InputPreset, p: PointerState, travel_px: f32) -> bool {
    let _ = preset; // La regla es común hoy; el parámetro fija el contrato.

    // `is_nan` explícito: `NaN <= x` es FALSO, así que un recorrido NaN se
    // colaría como arrastre en vez de como click. No debería llegar nunca un
    // NaN aquí, pero un imposible no justifica dejar la decisión al azar.
    !p.alt && !p.middle && !travel_px.is_nan() && travel_px <= CLICK_TRAVEL_THRESHOLD_PX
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

/// ¿El modificador de PANEO del editor 2D reclama el botón izquierdo?
///
/// En el editor el LMB es la HERRAMIENTA (traza pliegues, mueve extremos,
/// rubber-band, guías), así que no puede panear también. `Espacio` mantenido es
/// el estándar de facto de los editores gráficos (Photoshop, Figma, Illustrator,
/// Inkscape, Blender): mientras está pulsado el LMB panea y NINGUNA herramienta
/// dibuja ni selecciona; al soltarlo todo vuelve a la normalidad. Funciona en
/// trackpad, donde el botón central es inalcanzable (Fase 5.0). Es la mano
/// TEMPORAL; la permanente es la herramienta Mano (H), ver
/// [`editor_hand_active`]. (La Fase 5.8 retiró una «mano» del VISOR 3D porque
/// allí desplazaba el modelo cuando lo esperado era orbitarlo; en el editor 2D
/// el papel es plano y desplazarlo es justo lo esperado.)
///
/// UNA definición: la consultan tanto el paneo como las herramientas que ceden
/// el botón. En el editor 2D `Espacio` NO colisiona con Plegar/Pausar, que está
/// gateado a la vista 3D asentada (`fold_animation_input`).
pub fn editor_pan_modifier(space_pressed: bool) -> bool {
    space_pressed
}

/// Qué pide el usuario al historial este fotograma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryAction {
    None,
    Undo,
    Redo,
}

/// Funde TECLADO y BOTONES en una sola decisión de historial (contrato de 4.4:
/// un botón nunca reimplementa una acción). Convenios estándar: `Ctrl+Z`
/// deshace, y rehacer admite tanto `Ctrl+Y` como `Ctrl+Shift+Z` — las dos
/// costumbres conviven en el mismo predicado en vez de en dos ramas dispersas.
/// El botón NO exige Ctrl (ya es un gesto explícito).
pub fn history_action(
    ctrl: bool,
    shift: bool,
    z: bool,
    y: bool,
    undo_button: bool,
    redo_button: bool,
) -> HistoryAction {
    if redo_button || (ctrl && (y || (z && shift))) {
        HistoryAction::Redo
    } else if undo_button || (ctrl && z && !shift) {
        HistoryAction::Undo
    } else {
        HistoryAction::None
    }
}

/// El cursor que pide el LIENZO del editor. Lo traduce `app::drag_cursor` al
/// del sistema; aquí no hay tipos de Bevy, como en el resto del módulo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasCursor {
    Default,
    /// Mano abierta: aquí se puede arrastrar la cámara.
    Grab,
    /// Mano cerrada: se está arrastrando.
    Grabbing,
}

/// El cursor del lienzo del editor, o `None` si no le toca decidir.
///
/// - `dragging`: se está arrastrando la cámara (paneo en curso).
/// - `over_ui`: el puntero está sobre un panel de egui.
/// - `hand_active`: la mano está activa ([`editor_hand_active`]).
/// - `current_is_ours`: el cursor actual es uno de los nuestros (mano).
///
/// Sobre la interfaz NO se escribe un cursor que no sea nuestro: `bevy_egui`
/// solo escribe el suyo cuando CAMBIA (el de redimensionar el borde de un panel,
/// el de texto), así que pisarlo lo borraría para siempre. Pero la mano que
/// traíamos del lienzo SÍ se quita: si no, se quedaba puesta sobre la barra
/// lateral y la cabecera, anunciando un gesto que ahí no existe.
pub fn canvas_cursor(
    dragging: bool,
    over_ui: bool,
    hand_active: bool,
    current_is_ours: bool,
) -> Option<CanvasCursor> {
    if dragging {
        return Some(CanvasCursor::Grabbing);
    }
    if over_ui {
        return current_is_ours.then_some(CanvasCursor::Default);
    }
    Some(if hand_active { CanvasCursor::Grab } else { CanvasCursor::Default })
}

/// ¿La MANO está activa? Con la herramienta Mano (H) o con Espacio mantenido.
/// Con ella, el botón izquierdo mueve el papel desde cualquier sitio.
///
/// Sustituye a la manito automática fuera del papel, que cambiaba lo que hace
/// el botón izquierdo según donde cayera el puntero —papel, banda de regla o
/// lienzo—, con una frontera que no se ve. Ahora lo decide la herramienta.
pub fn editor_hand_active(tool_is_hand: bool, space_pressed: bool) -> bool {
    tool_is_hand || editor_pan_modifier(space_pressed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pointer(left: bool, middle: bool, right: bool, shift: bool, alt: bool) -> PointerState {
        PointerState { left, middle, right, shift, alt, ctrl: false }
    }

    /// Las 64 combinaciones de botones/modificadores: para barrer el espacio
    /// COMPLETO de estados de puntero en los invariantes de la mano (5.0), en
    /// vez de fiarse de los casos que se nos ocurran a mano.
    fn all_pointer_states() -> impl Iterator<Item = PointerState> {
        (0..64u8).map(|bits| PointerState {
            left: bits & 1 != 0,
            middle: bits & 2 != 0,
            right: bits & 4 != 0,
            shift: bits & 8 != 0,
            alt: bits & 16 != 0,
            ctrl: bits & 32 != 0,
        })
    }

    const PRESETS: [InputPreset; 3] = [InputPreset::Blender, InputPreset::Maya, InputPreset::Cad];

    /// GARANTIZA: en 3D el botón derecho mueve el papel en los tres presets, y con la mano también
    /// el izquierdo; sin ella el izquierdo gira, y Alt+derecho sigue siendo el zoom de Maya.
    #[test]
    fn the_hand_moves_the_paper_in_3d() {
        let left = pointer(true, false, false, false, false);
        let right = pointer(false, false, true, false, false);
        let central = pointer(false, true, false, false, false);
        for preset in PRESETS {
            assert_eq!(viewer_drag(preset, left, false), CameraDragAction::Orbit);
            assert_eq!(viewer_drag(preset, left, true), CameraDragAction::Pan);
            for hand in [false, true] {
                assert_eq!(viewer_drag(preset, right, hand), CameraDragAction::Pan);
                assert_eq!(viewer_drag(preset, central, hand), drag_action(preset, central));
            }
        }
        let alt_right = pointer(false, false, true, false, true);
        assert_eq!(drag_action(InputPreset::Maya, alt_right), CameraDragAction::ZoomDrag);
    }

    /// GARANTIZA la tabla CRUDA del preset Blender: MMB orbita, Shift+MMB panea,
    /// Alt+LMB orbita, Alt+Shift+LMB panea.
    ///
    /// Mide `preset_drag_action`, SIN el defecto de 5.8 encima. Por eso aquí el
    /// arrastre izquierdo limpio sigue siendo `None`: a este nivel el preset no
    /// le asigna nada, y ese hueco es justo el que 5.8 ocupa sin pisar a nadie.
    /// Que el hueco siga existiendo es lo que hace legítimo el defecto, así que
    /// este test lo custodia.
    #[test]
    fn blender_mapping() {
        let p = InputPreset::Blender;
        assert_eq!(
            preset_drag_action(p, pointer(false, true, false, false, false)),
            CameraDragAction::Orbit
        );
        assert_eq!(
            preset_drag_action(p, pointer(false, true, false, true, false)),
            CameraDragAction::Pan
        );
        assert_eq!(
            preset_drag_action(p, pointer(true, false, false, false, true)),
            CameraDragAction::Orbit
        );
        assert_eq!(
            preset_drag_action(p, pointer(true, false, false, true, true)),
            CameraDragAction::Pan
        );
        assert_eq!(
            preset_drag_action(p, pointer(true, false, false, false, false)),
            CameraDragAction::None
        );
    }

    /// GARANTIZA la tabla CRUDA del preset Maya (`preset_drag_action`, sin el
    /// defecto de 5.8 encima): Alt+LMB orbita, Alt+MMB y Shift+MMB panean,
    /// Alt+RMB hace zoom por arrastre.
    #[test]
    fn maya_mapping() {
        let p = InputPreset::Maya;
        assert_eq!(
            preset_drag_action(p, pointer(true, false, false, false, true)),
            CameraDragAction::Orbit
        );
        assert_eq!(
            preset_drag_action(p, pointer(false, true, false, false, true)),
            CameraDragAction::Pan
        );
        assert_eq!(
            preset_drag_action(p, pointer(false, true, false, true, false)),
            CameraDragAction::Pan
        );
        assert_eq!(
            preset_drag_action(p, pointer(false, false, true, false, true)),
            CameraDragAction::ZoomDrag
        );
        assert_eq!(
            preset_drag_action(p, pointer(false, true, false, false, false)),
            CameraDragAction::None
        );
    }

    /// GARANTIZA la tabla CRUDA del preset CAD estilo Fusion 360
    /// (`preset_drag_action`, sin el defecto de 5.8 encima): MMB panea,
    /// Shift+MMB orbita.
    #[test]
    fn cad_mapping() {
        let p = InputPreset::Cad;
        assert_eq!(
            preset_drag_action(p, pointer(false, true, false, false, false)),
            CameraDragAction::Pan
        );
        assert_eq!(
            preset_drag_action(p, pointer(false, true, false, true, false)),
            CameraDragAction::Orbit
        );
        assert_eq!(
            preset_drag_action(p, pointer(true, false, false, false, false)),
            CameraDragAction::None
        );
    }

    /// EL TEST DE 5.8 — el arrastre izquierdo LIMPIO ORBITA en los TRES
    /// presets, sin modo, sin tecla y sin modificador.
    ///
    /// Es literalmente lo que se pidió: "el modelo 3D se debe poder mover con el
    /// click apretado hacia cualquier lado, de forma 3D". ORBIT, no Pan: Pan
    /// traslada y deja el papel visto desde el mismo ángulo siempre; solo Orbit
    /// enseña los otros lados. Y sin `P` de por medio: no hay modo que armar.
    #[test]
    fn plain_left_drag_orbits_in_every_preset_with_no_mode_to_arm() {
        for preset in PRESETS {
            let plain_left = pointer(true, false, false, false, false);
            assert_eq!(
                drag_action(preset, plain_left),
                CameraDragAction::Orbit,
                "el arrastre izquierdo limpio debe GIRAR en {preset:?}"
            );
        }
    }

    /// GARANTIZA (5.8): `Shift`+arrastre izquierdo PANEA en los tres presets.
    ///
    /// Es el reemplazo honesto de la mano de 5.0: conserva la traslación sin
    /// botón central (la razón real por la que la mano existía, y que en
    /// trackpad seguía siendo inalcanzable de otro modo) pero sin gastar un modo
    /// en ella.
    #[test]
    fn shift_left_drag_pans_in_every_preset() {
        for preset in PRESETS {
            let shift_left = pointer(true, false, false, true, false);
            assert_eq!(
                drag_action(preset, shift_left),
                CameraDragAction::Pan,
                "Shift+arrastre debe TRASLADAR en {preset:?}"
            );
        }
    }

    /// GARANTIZA (5.8) el invariante de convivencia: el defecto NUNCA pisa un
    /// gesto del preset. Barrido de las 64 combinaciones × 3 presets.
    ///
    /// Donde el preset ya decide algo, decide él. Donde deja `None`, el defecto
    /// solo puede reclamarlo si hay LMB sin Alt. Sin este test, "poner orbit en
    /// el arrastre izquierdo" podría romper en silencio Alt+LMB (orbitar en
    /// Blender/Maya) o Alt+Shift+LMB (panear en Blender) y volver mentirosa la
    /// tabla del módulo.
    #[test]
    fn the_default_left_drag_never_overrides_a_preset_gesture() {
        for preset in PRESETS {
            for p in all_pointer_states() {
                let from_preset = preset_drag_action(preset, p);
                let actual = drag_action(preset, p);
                if !matches!(from_preset, CameraDragAction::None) {
                    assert_eq!(
                        actual, from_preset,
                        "el defecto pisó un gesto del preset {preset:?} en {p:?}"
                    );
                } else if p.left && !p.alt {
                    let expected =
                        if p.shift { CameraDragAction::Pan } else { CameraDragAction::Orbit };
                    assert_eq!(actual, expected, "el defecto debe tomar el LMB libre en {p:?}");
                } else if p.right && !p.middle && !p.alt {
                    assert_eq!(actual, CameraDragAction::Pan, "el derecho libre es la mano: {p:?}");
                } else {
                    assert_eq!(
                        actual,
                        CameraDragAction::None,
                        "sin LMB libre el defecto no hace nada en {p:?}"
                    );
                }
            }
        }
    }

    /// GARANTIZA (5.8) que el defecto COINCIDE con lo que los presets ya
    /// asignaban a sus variantes con Alt, en vez de contradecirlas.
    ///
    /// Es lo que hace que 5.8 no sea un parche pegado encima: Blender y Maya ya
    /// decían "Alt+LMB orbita", y Blender ya decía "Alt+Shift+LMB panea". El
    /// defecto nuevo dice exactamente lo mismo SIN Alt. Si alguien cambiara el
    /// defecto a otra cosa (pan con arrastre limpio, por ejemplo), este test lo
    /// cazaría: la tabla del módulo dejaría de ser coherente consigo misma.
    #[test]
    fn the_default_agrees_with_what_the_presets_already_said_with_alt() {
        for preset in [InputPreset::Blender, InputPreset::Maya] {
            assert_eq!(
                drag_action(preset, pointer(true, false, false, false, true)),
                drag_action(preset, pointer(true, false, false, false, false)),
                "Alt+LMB y LMB deben ORBITAR igual en {preset:?}"
            );
        }
        assert_eq!(
            drag_action(InputPreset::Blender, pointer(true, false, false, true, true)),
            drag_action(InputPreset::Blender, pointer(true, false, false, true, false)),
            "Alt+Shift+LMB y Shift+LMB deben PANEAR igual en Blender"
        );
    }

    /// EL OTRO TEST DE 5.8 — click y arrastre se reparten el botón izquierdo
    /// por el MOVIMIENTO, no por un modo.
    ///
    /// Un toque (recorrido bajo el umbral) selecciona; en cuanto el recorrido lo
    /// supera, el gesto es un arrastre y ya NO selecciona: la cámara ya giró, y
    /// un gesto no puede significar dos cosas. El umbral es inclusivo por abajo
    /// (justo en el umbral todavía es click) y este test fija esa frontera.
    #[test]
    fn a_touch_selects_and_a_drag_does_not() {
        for preset in PRESETS {
            let plain_left = pointer(true, false, false, false, false);
            assert!(click_selects(preset, plain_left, 0.0), "un toque exacto selecciona");
            assert!(
                click_selects(preset, plain_left, CLICK_TRAVEL_THRESHOLD_PX),
                "justo EN el umbral todavía es click"
            );
            assert!(
                !click_selects(preset, plain_left, CLICK_TRAVEL_THRESHOLD_PX + 0.001),
                "pasado el umbral es arrastre y NO selecciona"
            );
            assert!(
                !click_selects(preset, plain_left, 500.0),
                "un arrastre largo jamás selecciona"
            );
        }
    }

    /// GARANTIZA (5.8): un recorrido NaN NO se cuela como click.
    ///
    /// `NaN <= umbral` es FALSO, así que la comparación sola ya lo trataría como
    /// arrastre; el `is_nan` explícito está para que eso sea una DECISIÓN escrita
    /// y no un accidente del orden de los operandos. Que nadie lo "simplifique".
    #[test]
    fn a_nan_travel_is_never_a_click() {
        for preset in PRESETS {
            assert!(!click_selects(preset, pointer(true, false, false, false, false), f32::NAN));
        }
    }

    /// GARANTIZA (5.8): los gestos del preset siguen sin seleccionar (Alt+LMB
    /// orbita, LMB+MMB es un gesto de cámara), con cualquier recorrido.
    #[test]
    fn preset_camera_gestures_never_select_however_short() {
        for preset in PRESETS {
            for travel in [0.0f32, 1.0, CLICK_TRAVEL_THRESHOLD_PX, 100.0] {
                assert!(
                    !click_selects(preset, pointer(true, false, false, false, true), travel),
                    "Alt+LMB no selecciona ({preset:?}, recorrido {travel})"
                );
                assert!(
                    !click_selects(preset, pointer(true, true, false, false, false), travel),
                    "LMB+MMB no selecciona ({preset:?}, recorrido {travel})"
                );
            }
        }
    }

    /// GARANTIZA (5.8): una PULSACIÓN izquierda limpia puede iniciar un gesto de
    /// interacción (agarrar el gizmo) en los tres presets, y Alt+LMB o LMB+MMB
    /// no — son cámara.
    ///
    /// El gesto se decide al PULSAR y la selección al SOLTAR, y eso NO es una
    /// incoherencia: agarrar el gizmo exige saber qué hay bajo el cursor en el
    /// instante de pulsar, mientras que distinguir click de arrastre exige
    /// esperar a soltar. Son dos preguntas distintas en dos momentos distintos.
    #[test]
    fn a_plain_left_press_can_start_a_gesture_but_a_camera_gesture_cannot() {
        for preset in PRESETS {
            assert!(gesture_start_allowed(preset, pointer(true, false, false, false, false)));
            assert!(!gesture_start_allowed(preset, pointer(true, false, false, false, true)));
            assert!(!gesture_start_allowed(preset, pointer(true, true, false, false, false)));
            assert!(!gesture_start_allowed(preset, pointer(false, false, false, false, false)));
        }
    }

    /// GARANTIZA (4.3): en TODOS los presets la rueda sin Ctrl PLIEGA y con
    /// Ctrl hace ZOOM, conservando la magnitud firmada; los demás
    /// modificadores (Shift/Alt) no cambian la decisión; y la rueda quieta no
    /// hace nada, con o sin Ctrl.
    #[test]
    fn scroll_folds_without_ctrl_and_zooms_with_ctrl() {
        for preset in [InputPreset::Blender, InputPreset::Maya, InputPreset::Cad] {
            let plain = PointerState::default();
            let ctrl = PointerState { ctrl: true, ..Default::default() };
            assert_eq!(scroll_action(preset, plain, 1.0), ScrollAction::Fold(1.0));
            assert_eq!(scroll_action(preset, plain, -2.5), ScrollAction::Fold(-2.5));
            assert_eq!(scroll_action(preset, ctrl, 1.0), ScrollAction::Zoom(1.0));
            assert_eq!(scroll_action(preset, ctrl, -2.5), ScrollAction::Zoom(-2.5));
            // Shift/Alt no participan en la decisión de la rueda.
            let shift_alt = PointerState { shift: true, alt: true, ..Default::default() };
            assert_eq!(scroll_action(preset, shift_alt, 1.0), ScrollAction::Fold(1.0));
            // Rueda quieta: nada, con o sin Ctrl.
            assert_eq!(scroll_action(preset, plain, 0.0), ScrollAction::None);
            assert_eq!(scroll_action(preset, ctrl, 0.0), ScrollAction::None);
        }
    }

    /// GARANTIZA (4.3): una línea completa de rueda es EXACTAMENTE un frame
    /// (misma unidad que ←/→), las fracciones de trackpad no producen paso
    /// hasta completar la línea (quedan como residuo firmado) y la
    /// acumulación residuo+delta alcanza el paso sin perder desplazamiento.
    #[test]
    fn fold_scroll_steps_accumulates_trackpad_fractions() {
        assert_eq!(fold_scroll_steps(1.0), (1, 0.0));
        assert_eq!(fold_scroll_steps(-1.0), (-1, 0.0));
        assert_eq!(fold_scroll_steps(3.0), (3, 0.0));

        let (steps, rest) = fold_scroll_steps(2.5);
        assert_eq!(steps, 2);
        assert!((rest - 0.5).abs() < 1e-6);

        let (steps, rest) = fold_scroll_steps(-0.4);
        assert_eq!(steps, 0, "una fracción no completa la línea");
        assert!((rest + 0.4).abs() < 1e-6, "el residuo conserva el signo");

        // Acumulación entre ticks: 0.6 + 0.6 completa una línea y deja ~0.2.
        let (steps, rest) = fold_scroll_steps(0.6);
        assert_eq!(steps, 0);
        let (steps, rest) = fold_scroll_steps(rest + 0.6);
        assert_eq!(steps, 1);
        assert!((rest - 0.2).abs() < 1e-6);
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

    /// GARANTIZA (5.8): selección y cámara comparten el botón izquierdo sin
    /// competir, porque los separa el TIEMPO y el MOVIMIENTO, no el botón.
    ///
    /// Este test sustituye a `selection_click_never_conflicts_with_camera`, que
    /// afirmaba que el arrastre izquierdo limpio NO es cámara en ningún preset.
    /// Eso era cierto hasta 5.7 y deja de serlo a propósito en 5.8: ahora ese
    /// arrastre ORBITA. El invariante que sobrevive —y que es el que de verdad
    /// importaba— es que **un gesto nunca significa dos cosas a la vez**: si
    /// giró, no selecciona; si seleccionó, no giró.
    ///
    /// No hay ninguna combinación de puntero ni ningún recorrido en la que el
    /// mismo gesto haga cámara Y selección. Se comprueba barriendo las 64
    /// combinaciones × 3 presets × recorridos a ambos lados del umbral, en vez
    /// de fiarse de los casos que se nos ocurran.
    #[test]
    fn a_gesture_never_means_two_things_at_once() {
        for preset in PRESETS {
            for p in all_pointer_states() {
                for travel in [0.0f32, CLICK_TRAVEL_THRESHOLD_PX, 200.0] {
                    let moves_camera = !matches!(drag_action(preset, p), CameraDragAction::None)
                        && travel > CLICK_TRAVEL_THRESHOLD_PX;
                    let selects = click_selects(preset, p, travel) && p.left;
                    assert!(
                        !(moves_camera && selects),
                        "el gesto {p:?} con recorrido {travel} hace cámara Y selección en {preset:?}"
                    );
                }
            }
        }
    }

    /// GARANTIZA: `Espacio` reclama el botón izquierdo para panear y sin él las
    /// herramientas lo conservan — el contrato que hace que dibujar y panear
    /// convivan en el mismo botón sin modos.
    #[test]
    fn space_claims_the_left_button_for_panning() {
        assert!(editor_pan_modifier(true), "con Espacio, el LMB panea");
        assert!(!editor_pan_modifier(false), "sin Espacio, el LMB es la herramienta");
    }

    /// GARANTIZA: teclado y botón desembocan en la MISMA decisión, y las dos
    /// costumbres de rehacer (Ctrl+Y y Ctrl+Shift+Z) valen igual.
    #[test]
    fn history_fuses_keyboard_and_buttons() {
        use HistoryAction::{None as Nada, Redo, Undo};
        assert_eq!(history_action(true, false, true, false, false, false), Undo, "Ctrl+Z");
        assert_eq!(history_action(true, false, false, true, false, false), Redo, "Ctrl+Y");
        assert_eq!(history_action(true, true, true, false, false, false), Redo, "Ctrl+Shift+Z");
        assert_eq!(history_action(false, false, false, false, true, false), Undo, "boton deshacer");
        assert_eq!(history_action(false, false, false, false, false, true), Redo, "boton rehacer");
        // Sin Ctrl, las teclas sueltas NO tocan el historial (se escriben letras).
        assert_eq!(history_action(false, false, true, true, false, false), Nada, "Z/Y sueltas");
        assert_eq!(history_action(true, false, false, false, false, false), Nada, "Ctrl solo");
    }

    /// GARANTIZA: sobre la INTERFAZ (barra lateral, cabecera) no hay manito.
    /// El panel se dibuja encima del lienzo, y debajo el puntero cae fuera del
    /// papel: la zona de paneo. El arrastre ya respetaba la interfaz, pero el
    /// cursor no, y anunciaba un gesto que ahí no existe.
    #[test]
    fn over_the_ui_there_is_no_hand() {
        // Veníamos del lienzo con la manito puesta: se quita.
        assert_eq!(canvas_cursor(false, true, true, true), Some(CanvasCursor::Default));
    }

    /// GARANTIZA: sobre la interfaz, un cursor que NO es nuestro (el de
    /// redimensionar el borde del panel, el de texto) no se toca. `bevy_egui`
    /// solo lo escribe cuando cambia, así que pisarlo lo borraría para siempre.
    #[test]
    fn over_the_ui_the_ui_cursor_is_left_alone() {
        assert_eq!(canvas_cursor(false, true, true, false), None);
        assert_eq!(canvas_cursor(false, true, false, false), None);
    }

    /// GARANTIZA: mientras se ARRASTRA, la mano cerrada se mantiene aunque el
    /// puntero pase por encima de un panel: el gesto sigue vivo.
    #[test]
    fn a_drag_in_progress_keeps_the_closed_hand_everywhere() {
        for over_ui in [false, true] {
            assert_eq!(canvas_cursor(true, over_ui, false, true), Some(CanvasCursor::Grabbing));
        }
    }

    /// GARANTIZA: en el lienzo, mano abierta cuando la mano está ACTIVA
    /// (herramienta Mano o Espacio) y cursor normal si no.
    #[test]
    fn on_the_canvas_the_hand_shows_when_the_hand_is_active() {
        assert_eq!(canvas_cursor(false, false, true, false), Some(CanvasCursor::Grab));
        assert_eq!(canvas_cursor(false, false, false, true), Some(CanvasCursor::Default));
    }

    /// GARANTIZA: la mano está activa con la HERRAMIENTA Mano (H) o con
    /// Espacio mantenido, y con ninguna de las dos no. Sustituye a la manito
    /// automática fuera del papel, que cambiaba lo que hace el botón izquierdo
    /// según donde cayera el puntero, con una frontera que no se ve.
    #[test]
    fn the_hand_is_the_hand_tool_or_space() {
        assert!(editor_hand_active(true, false), "herramienta Mano");
        assert!(editor_hand_active(false, true), "Espacio mantenido");
        assert!(!editor_hand_active(false, false), "ni una ni otra");
    }
}
