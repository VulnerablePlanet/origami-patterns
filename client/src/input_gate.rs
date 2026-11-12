//! H2 (L19c): el teclado es de egui mientras egui lo quiere.
//!
//! Escribir en un campo de texto (el nombre del proyecto, el buscador de la paleta,
//! un valor numérico…) NO puede disparar los atajos del editor: una «s» no cambia de
//! herramienta, Retroceso no borra la selección, el espacio no mueve el lienzo.
//! `bevy_egui` no lo evita por defecto (`enable_absorb_bevy_input_system` está apagado
//! a propósito: absorbería también el puntero y los arrastres del lienzo).
//!
//! La puerta es UNA y está en el origen: cuando egui quiere el teclado, se vacía
//! `ButtonInput<KeyCode>` antes de que ningún sistema del editor lo lea. Así cubre a
//! TODOS los lectores (los de hoy y los que se añadan) sin tocar cada `run_if`, y NO
//! afecta al puntero. egui lee sus propias teclas de los mensajes de entrada, no de
//! `ButtonInput`, así que el campo de texto sigue funcionando igual.
//!
//! Solo corre en la pantalla del editor: la lista de proyectos gestiona a propósito
//! las teclas de su buscador y del renombrado (Escape, Supr, F2) en su propio sitio.

use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;

/// Si egui quiere el teclado (un campo con el foco, o un menú abierto), olvida las
/// teclas de este fotograma, también las que siguen pulsadas.
pub fn gate_keys(egui_wants_keyboard: bool, keys: &mut ButtonInput<KeyCode>) {
    if egui_wants_keyboard {
        keys.reset_all();
    }
}

/// El sistema: va en `PreUpdate`, después de que Bevy lea el teclado, y lee el valor
/// que egui publicó al final del fotograma anterior.
pub fn gate_keyboard_for_egui(
    wants: Option<Res<EguiWantsInput>>,
    keys: Option<ResMut<ButtonInput<KeyCode>>>,
) {
    let (Some(wants), Some(mut keys)) = (wants, keys) else { return };
    // Sin teclas pulsadas no hay nada que vaciar (y no se marca el recurso cambiado).
    if wants.wants_any_keyboard_input()
        && keys.get_pressed().len() + keys.get_just_pressed().len() > 0
    {
        gate_keys(true, &mut keys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn con_el_teclado_de_egui_se_vacian_las_teclas() {
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::KeyS);
        keys.press(KeyCode::Space);
        gate_keys(true, &mut keys);
        assert!(!keys.just_pressed(KeyCode::KeyS));
        assert!(!keys.pressed(KeyCode::Space), "tampoco las que siguen pulsadas");
    }

    #[test]
    fn sin_el_teclado_de_egui_no_se_toca_nada() {
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::KeyS);
        gate_keys(false, &mut keys);
        assert!(keys.just_pressed(KeyCode::KeyS) && keys.pressed(KeyCode::KeyS));
    }
}
