//! Adaptador Bevy del panel de botones on-screen y el overlay de ayuda (4.4).
//!
//! Misma regla que `app`: aquí NO vive lógica. El catálogo de botones, el
//! texto de la ayuda y el estado de visibilidad son de `ui_panel` (puro); los
//! systems de este módulo solo (1) montan los nodos `bevy_ui` en Startup,
//! (2) traducen el flanco de `Interaction::Pressed` de cada botón a un
//! mensaje [`UiActionMsg`] que consumen LOS MISMOS systems de teclado de
//! `app` — un botón jamás reimplementa una acción —, (3) pintan
//! hover/pulsado y el deshabilitado del botón "Generar" con el predicado
//! compartido (`ui_panel::generate_button_enabled`), y (4) alternan el
//! overlay de ayuda con `H` o su botón "?".

use bevy::prelude::*;

use crate::app::{InferenceState, InferenceStateRes};
use crate::editor_ui::EditorFeedbackRes;
use crate::ui_panel::{self, HelpOverlay, UiAction};

/// Tamaño de fuente de las etiquetas de los botones (panel discreto).
const BUTTON_FONT_SIZE: f32 = 12.0;
/// Tamaño de fuente del overlay de ayuda (texto de lectura, algo mayor).
const HELP_FONT_SIZE: f32 = 13.0;
/// Fondos del botón según interacción, y el deshabilitado de "Generar".
const BUTTON_BG: Color = Color::srgba(0.13, 0.13, 0.16, 0.92);
const BUTTON_BG_HOVER: Color = Color::srgba(0.24, 0.24, 0.30, 0.95);
const BUTTON_BG_PRESSED: Color = Color::srgba(0.36, 0.33, 0.18, 0.95);
const BUTTON_BG_DISABLED: Color = Color::srgba(0.10, 0.10, 0.11, 0.55);
/// Fondo del botón "Construir 3D" cuando el último intento fue RECHAZADO
/// (4.1: feedback mínimo — el motivo completo queda consultable en
/// `EditorFeedbackRes` y en el log; la 4.2 pintará el feedback fino).
const BUTTON_BG_ERROR: Color = Color::srgba(0.45, 0.12, 0.10, 0.95);
/// Color del texto de los botones y su variante deshabilitada.
const BUTTON_TEXT: Color = Color::srgb(0.92, 0.92, 0.94);
const BUTTON_TEXT_DISABLED: Color = Color::srgb(0.55, 0.55, 0.58);
/// Fondo del contenedor del panel (más tenue que los botones) y de la ayuda.
const PANEL_BG: Color = Color::srgba(0.05, 0.05, 0.07, 0.55);
const HELP_BG: Color = Color::srgba(0.05, 0.05, 0.07, 0.92);

/// Mensaje "se pulsó un botón que pide esta acción". Uno por click, en el
/// flanco de `Interaction::Pressed` (mismo criterio que `just_pressed` de
/// teclado). Los consumidores son los systems de `app` de cada acción (que
/// funden tecla O botón sobre el mismo predicado de `input_map`) y
/// [`toggle_help`].
#[derive(Message)]
pub struct UiActionMsg(pub UiAction);

/// Estado del overlay de ayuda (puro en `ui_panel`, wrapper para el ECS).
#[derive(Resource, Default)]
pub struct HelpOverlayRes(pub HelpOverlay);

/// Botón del panel: la acción que emite al pulsarse.
#[derive(Component)]
pub struct ActionButton(pub UiAction);

/// Marcador del botón "Generar": su habilitado visual depende del estado de
/// la inferencia (deshabilitado mientras hay una petición en vuelo).
#[derive(Component)]
pub struct GenerateButton;

/// Marcador del botón "Construir 3D" (4.1): su fondo refleja el veredicto del
/// último intento de construcción (rojo si fue rechazado) — el estado de
/// verdad es `EditorFeedbackRes` (puro en `editor`), nunca el color.
#[derive(Component)]
pub struct BuildButton;

/// Marcador del nodo raíz del overlay de ayuda (su `Visibility` refleja el
/// estado puro de [`HelpOverlayRes`], nunca al revés).
#[derive(Component)]
pub struct HelpPanel;

/// Monta el panel de acciones (esquina superior derecha, discreto: el slider
/// vive abajo al centro y la escena se encuadra al centro) y el overlay de
/// ayuda (esquina superior izquierda, oculto de fábrica).
pub fn spawn_ui(mut commands: Commands) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(10.0),
                right: Val::Px(10.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                padding: UiRect::all(Val::Px(6.0)),
                // En Bevy 0.18 el radio de borde es un CAMPO de `Node`, ya no
                // un componente aparte.
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(PANEL_BG),
        ))
        .with_children(|panel| {
            for spec in ui_panel::PANEL_BUTTONS {
                let mut button = panel.spawn((
                    Button,
                    ActionButton(spec.action),
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                        justify_content: JustifyContent::Center,
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(BUTTON_BG),
                ));
                button.with_children(|b| {
                    b.spawn((
                        Text::new(spec.label),
                        TextFont { font_size: BUTTON_FONT_SIZE, ..default() },
                        TextColor(BUTTON_TEXT),
                    ));
                });
                if spec.action == UiAction::Generate {
                    button.insert(GenerateButton);
                }
                if spec.action == UiAction::BuildFromSketch {
                    button.insert(BuildButton);
                }
            }
        });

    commands
        .spawn((
            HelpPanel,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(10.0),
                left: Val::Px(10.0),
                padding: UiRect::all(Val::Px(12.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(HELP_BG),
            Visibility::Hidden,
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new(ui_panel::HELP_LINES.join("\n")),
                TextFont { font_size: HELP_FONT_SIZE, ..default() },
                TextColor(BUTTON_TEXT),
            ));
        });
}

/// Flanco de pulsado de cada botón → mensaje con su acción. El botón
/// "Generar" respeta el MISMO predicado que la tecla `G`
/// (`ui_panel::generate_button_enabled`): deshabilitado mientras hay una
/// petición en vuelo, no emite nada (defensa doble: el consumidor
/// `app::request_inference` vuelve a pasar por `generate_requested`).
pub fn emit_button_actions(
    buttons: Query<(&Interaction, &ActionButton), Changed<Interaction>>,
    inference: Res<InferenceStateRes>,
    mut writer: MessageWriter<UiActionMsg>,
) {
    let loading = matches!(inference.0, InferenceState::Loading);
    for (interaction, action) in &buttons {
        if *interaction != Interaction::Pressed {
            continue;
        }
        if action.0 == UiAction::Generate && !ui_panel::generate_button_enabled(loading) {
            continue;
        }
        writer.write(UiActionMsg(action.0));
    }
}

/// Pinta el estado de cada botón: hover/pulsado y, para "Generar", el
/// deshabilitado mientras hay una inferencia en vuelo — la MISMA política que
/// bloquea la tecla `G`, vía el predicado compartido. Recorre ~7 botones por
/// frame (más barato que afinar filtros de cambio) pero solo ESCRIBE si el
/// color difiere, para no invalidar el render de UI en frames quietos.
/// Datos de query de un botón del panel para [`button_visuals`] (alias:
/// clippy `type_complexity`, y da nombre al patrón "botón con marcadores
/// opcionales de política visual").
type ButtonVisualQuery = (
    &'static Interaction,
    &'static mut BackgroundColor,
    Option<&'static GenerateButton>,
    Option<&'static BuildButton>,
    &'static Children,
);

pub fn button_visuals(
    inference: Res<InferenceStateRes>,
    editor_feedback: Res<EditorFeedbackRes>,
    mut buttons: Query<ButtonVisualQuery>,
    mut texts: Query<&mut TextColor>,
) {
    let generate_enabled =
        ui_panel::generate_button_enabled(matches!(inference.0, InferenceState::Loading));
    let build_rejected = editor_feedback.0.is_rejected();
    for (interaction, mut bg, generate, build, children) in &mut buttons {
        let disabled = generate.is_some() && !generate_enabled;
        let target_bg = if disabled {
            BUTTON_BG_DISABLED
        } else if build.is_some() && build_rejected {
            // 4.1: el último "Construir 3D" fue rechazado — feedback mínimo
            // visible; se limpia solo al editar el sketch (el veredicto viejo
            // ya no describe el dibujo) o al construir con éxito.
            BUTTON_BG_ERROR
        } else {
            match interaction {
                Interaction::Pressed => BUTTON_BG_PRESSED,
                Interaction::Hovered => BUTTON_BG_HOVER,
                Interaction::None => BUTTON_BG,
            }
        };
        if bg.0 != target_bg {
            bg.0 = target_bg;
        }
        let target_text = if disabled { BUTTON_TEXT_DISABLED } else { BUTTON_TEXT };
        for child in children {
            if let Ok(mut color) = texts.get_mut(*child) {
                if color.0 != target_text {
                    color.0 = target_text;
                }
            }
        }
    }
}

/// `H` (o el botón "?") alterna el overlay de ayuda. SIN gates de vista o
/// gesto: la ayuda debe poder consultarse en cualquier momento, también en 2D
/// o a mitad de transición. El estado de verdad es [`HelpOverlayRes`] (puro);
/// la `Visibility` del nodo solo lo refleja.
pub fn toggle_help(
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    mut overlay: ResMut<HelpOverlayRes>,
    mut panels: Query<&mut Visibility, With<HelpPanel>>,
) {
    let button = actions.read().any(|msg| msg.0 == UiAction::ToggleHelp);
    if keys.just_pressed(KeyCode::KeyH) || button {
        overlay.0.toggle();
    }
    let target = if overlay.0.is_visible() { Visibility::Visible } else { Visibility::Hidden };
    for mut visibility in &mut panels {
        if *visibility != target {
            *visibility = target;
        }
    }
}

/// `true` si el cursor está sobre algún botón del panel (hover o pulsado).
/// El picking 3D del visor es propio (no `bevy_picking`) y no conoce los
/// nodos de UI: los systems de selección/gestos de `app` usan este predicado
/// para NO interpretar contra la escena un click destinado a un botón.
pub fn pointer_over_ui(buttons: &Query<&Interaction, With<Button>>) -> bool {
    buttons.iter().any(|interaction| *interaction != Interaction::None)
}
