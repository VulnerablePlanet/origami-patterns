//! Modelo de selección 2D del editor (Fase 6.1), PURO.
//!
//! Misma semántica DCC que la selección 3D del visor
//! (`client/src/selection.rs`), aplicada a elementos del documento:
//! - click reemplaza la selección por el objetivo;
//! - click con modificador (Ctrl/Shift) ALTERNA el objetivo sin tocar el
//!   resto;
//! - click en vacío limpia (con modificador, conserva);
//! - rubber-band: reemplaza con lo abarcado (con modificador, AÑADE).
//!
//! El orden de selección se conserva (Vec sin duplicados, no HashSet): el
//! inspector de 6.3 muestra "primero seleccionado" como referencia de
//! transformaciones, y el pintado de handles quiere orden estable.

use crate::document::ElementId;

/// Estado puro de selección: conjunto ordenado + hover.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection2D {
    selected: Vec<ElementId>,
    hovered: Option<ElementId>,
}

impl Selection2D {
    /// Elementos seleccionados en orden de selección.
    pub fn selected(&self) -> &[ElementId] {
        &self.selected
    }

    pub fn is_selected(&self, id: ElementId) -> bool {
        self.selected.contains(&id)
    }

    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    pub fn len(&self) -> usize {
        self.selected.len()
    }

    /// El único seleccionado, si hay exactamente uno (gate del inspector
    /// mono-elemento y de operaciones que exigen unicidad).
    pub fn single(&self) -> Option<ElementId> {
        match self.selected.as_slice() {
            [only] => Some(*only),
            _ => None,
        }
    }

    pub fn hovered(&self) -> Option<ElementId> {
        self.hovered
    }

    pub fn set_hover(&mut self, target: Option<ElementId>) {
        self.hovered = target;
    }

    /// Click sobre un elemento: reemplaza; con `multi`, alterna sin tocar el
    /// resto.
    pub fn click(&mut self, id: ElementId, multi: bool) {
        if multi {
            self.toggle(id);
        } else {
            self.selected.clear();
            self.selected.push(id);
        }
    }

    /// Click en vacío: limpia; con `multi` conserva (soltar Ctrl a mitad de
    /// una multiselección no debe destruirla).
    pub fn click_empty(&mut self, multi: bool) {
        if !multi {
            self.selected.clear();
        }
    }

    /// Alterna la pertenencia de `id` conservando el orden del resto.
    pub fn toggle(&mut self, id: ElementId) {
        if let Some(pos) = self.selected.iter().position(|s| *s == id) {
            self.selected.remove(pos);
        } else {
            self.selected.push(id);
        }
    }

    /// Rubber-band: reemplaza con `ids` (con `multi`, AÑADE los no presentes).
    /// Los duplicados de entrada colapsan conservando primera aparición.
    pub fn rubber_band(&mut self, ids: &[ElementId], multi: bool) {
        if !multi {
            self.selected.clear();
        }
        for id in ids {
            if !self.selected.contains(id) {
                self.selected.push(*id);
            }
        }
    }

    /// Selecciona exactamente `ids` (programático: "seleccionar grupo",
    /// "seleccionar todo"). Duplicados colapsan.
    pub fn select_exact(&mut self, ids: &[ElementId]) {
        self.selected.clear();
        for id in ids {
            if !self.selected.contains(id) {
                self.selected.push(*id);
            }
        }
    }

    pub fn clear(&mut self) {
        self.selected.clear();
    }

    /// Poda los IDs que ya no existen en el documento (llamar tras borrar
    /// elementos o deshacer: una selección jamás apunta a fantasmas).
    pub fn retain_existing(&mut self, exists: impl Fn(ElementId) -> bool) {
        self.selected.retain(|id| exists(*id));
        if let Some(h) = self.hovered {
            if !exists(h) {
                self.hovered = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA la semántica DCC del click: reemplaza sin modificador,
    /// alterna con él, y el click en vacío limpia solo sin modificador.
    #[test]
    fn click_semantics_match_dcc() {
        let mut s = Selection2D::default();
        s.click(1, false);
        s.click(2, false);
        assert_eq!(s.selected(), &[2], "click simple reemplaza");
        s.click(5, true);
        assert_eq!(s.selected(), &[2, 5], "multi añade conservando orden");
        s.click(2, true);
        assert_eq!(s.selected(), &[5], "multi sobre seleccionado lo quita");
        s.click_empty(true);
        assert_eq!(s.selected(), &[5], "vacío con multi conserva");
        s.click_empty(false);
        assert!(s.is_empty(), "vacío sin multi limpia");
    }

    /// GARANTIZA: rubber-band reemplaza o añade según el modificador, sin
    /// duplicados y con orden estable (primero lo previo, luego lo nuevo).
    #[test]
    fn rubber_band_replaces_or_extends() {
        let mut s = Selection2D::default();
        s.click(9, false);
        s.rubber_band(&[1, 2, 2, 3], false);
        assert_eq!(s.selected(), &[1, 2, 3], "sin multi reemplaza y dedupe");
        s.rubber_band(&[3, 4], true);
        assert_eq!(s.selected(), &[1, 2, 3, 4], "con multi añade los ausentes");
    }

    /// GARANTIZA: `single` solo con exactamente uno; `select_exact` es
    /// programático y dedupe; hover es independiente de la selección.
    #[test]
    fn single_exact_and_hover() {
        let mut s = Selection2D::default();
        assert_eq!(s.single(), None);
        s.select_exact(&[7, 7, 8]);
        assert_eq!(s.selected(), &[7, 8]);
        assert_eq!(s.single(), None, "dos seleccionados no es single");
        s.select_exact(&[7]);
        assert_eq!(s.single(), Some(7));
        s.set_hover(Some(99));
        assert_eq!(s.hovered(), Some(99), "hover no toca la selección");
        assert_eq!(s.selected(), &[7]);
    }

    /// GARANTIZA: la poda elimina fantasmas de selección Y de hover tras un
    /// borrado o undo (una selección jamás apunta a IDs inexistentes).
    #[test]
    fn retain_existing_prunes_ghosts() {
        let mut s = Selection2D::default();
        s.select_exact(&[1, 2, 3]);
        s.set_hover(Some(2));
        s.retain_existing(|id| id != 2);
        assert_eq!(s.selected(), &[1, 3]);
        assert_eq!(s.hovered(), None, "el hover fantasma también se poda");
    }
}
