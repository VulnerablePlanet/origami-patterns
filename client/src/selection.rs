//! Estado PURO de selección y hover, con la semántica estándar de los DCC:
//! click reemplaza la selección, Shift+click alterna (multiselección) y el
//! click en vacío deselecciona todo (salvo con Shift, que no hace nada).
//!
//! Sin dependencias de ECS: testeable headless. El system de picking de Bevy
//! solo traduce clicks a llamadas de este módulo.

use crate::picking::PickTarget;
use std::collections::BTreeSet;

/// Selección actual + elemento bajo el cursor. `BTreeSet` para un orden de
/// iteración determinista (render estable y tests reproducibles).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionState {
    selected: BTreeSet<PickTarget>,
    hovered: Option<PickTarget>,
}

impl SelectionState {
    /// Actualiza el elemento bajo el cursor (hover), sin tocar la selección.
    pub fn set_hover(&mut self, target: Option<PickTarget>) {
        self.hovered = target;
    }

    pub fn hovered(&self) -> Option<PickTarget> {
        self.hovered
    }

    /// Aplica un click. `additive` = Shift pulsado:
    /// - click sobre elemento: selección única (reemplaza la anterior);
    /// - Shift+click sobre elemento: lo añade o lo quita (toggle);
    /// - click en vacío: deselecciona todo;
    /// - Shift+click en vacío: conserva la selección.
    pub fn click(&mut self, target: Option<PickTarget>, additive: bool) {
        match (target, additive) {
            (Some(t), false) => {
                self.selected.clear();
                self.selected.insert(t);
            }
            (Some(t), true) => {
                if !self.selected.remove(&t) {
                    self.selected.insert(t);
                }
            }
            (None, false) => self.selected.clear(),
            (None, true) => {}
        }
    }

    pub fn is_selected(&self, target: PickTarget) -> bool {
        self.selected.contains(&target)
    }

    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    /// Selección en orden determinista.
    pub fn iter(&self) -> impl Iterator<Item = PickTarget> + '_ {
        self.selected.iter().copied()
    }

    /// Índice de la crease seleccionada si la selección es EXACTAMENTE una
    /// crease (condición de visibilidad del gizmo de rotación de 2.3; con
    /// multiselección o con un vértice seleccionado no hay bisagra unívoca).
    pub fn single_selected_crease(&self) -> Option<usize> {
        let mut iter = self.selected.iter();
        match (iter.next(), iter.next()) {
            (Some(&PickTarget::Crease(c)), None) => Some(c),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V0: PickTarget = PickTarget::Vertex(0);
    const V1: PickTarget = PickTarget::Vertex(1);
    const C2: PickTarget = PickTarget::Crease(2);

    /// GARANTIZA: el click simple selecciona el elemento y REEMPLAZA
    /// cualquier selección previa (semántica de selección única).
    #[test]
    fn click_replaces_selection() {
        let mut s = SelectionState::default();
        s.click(Some(V0), false);
        assert!(s.is_selected(V0));
        s.click(Some(C2), false);
        assert!(s.is_selected(C2) && !s.is_selected(V0));
        assert_eq!(s.iter().count(), 1);
    }

    /// GARANTIZA: Shift+click acumula elementos y un segundo Shift+click
    /// sobre el mismo elemento lo quita (toggle de multiselección), mezclando
    /// vértices y creases.
    #[test]
    fn shift_click_toggles_multiselection() {
        let mut s = SelectionState::default();
        s.click(Some(V0), false);
        s.click(Some(V1), true);
        s.click(Some(C2), true);
        assert!(s.is_selected(V0) && s.is_selected(V1) && s.is_selected(C2));
        s.click(Some(V1), true);
        assert!(!s.is_selected(V1), "el segundo Shift+click debe deseleccionar");
        assert_eq!(s.iter().count(), 2);
    }

    /// GARANTIZA: el click en vacío deselecciona todo; con Shift, lo conserva.
    #[test]
    fn click_empty_clears_but_shift_empty_keeps() {
        let mut s = SelectionState::default();
        s.click(Some(V0), false);
        s.click(Some(V1), true);
        s.click(None, true);
        assert_eq!(s.iter().count(), 2, "Shift+click en vacío no debe tocar la selección");
        s.click(None, false);
        assert!(s.is_empty(), "click en vacío debe deseleccionar todo");
    }

    /// GARANTIZA: `single_selected_crease` solo responde cuando la selección
    /// es exactamente una crease — nunca con un vértice, con multiselección
    /// ni con la selección vacía (condición de visibilidad del gizmo 2.3).
    #[test]
    fn single_selected_crease_requires_exactly_one_crease() {
        let mut s = SelectionState::default();
        assert_eq!(s.single_selected_crease(), None, "selección vacía");
        s.click(Some(V0), false);
        assert_eq!(s.single_selected_crease(), None, "un vértice no es bisagra");
        s.click(Some(C2), false);
        assert_eq!(s.single_selected_crease(), Some(2));
        s.click(Some(V0), true);
        assert_eq!(s.single_selected_crease(), None, "multiselección ⇒ sin gizmo");
    }

    /// GARANTIZA: el hover es independiente de la selección (moverse sobre
    /// elementos no selecciona) y la iteración es determinista (BTreeSet).
    #[test]
    fn hover_does_not_select_and_iteration_is_ordered() {
        let mut s = SelectionState::default();
        s.set_hover(Some(V1));
        assert!(s.is_empty());
        assert_eq!(s.hovered(), Some(V1));
        s.click(Some(C2), false);
        s.click(Some(V0), true);
        let order: Vec<_> = s.iter().collect();
        assert_eq!(order, vec![V0, C2], "Vertex(_) ordena antes que Crease(_) en el enum");
    }
}
