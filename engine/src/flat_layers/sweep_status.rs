// Port a Rust de Flat-Folder (https://github.com/origamimagiro/flat-folder), commit
// d50004815fb738d009e5b87b2307fbaefa717ef0. Origen: avl.js
// Copyright (c) 2022 Jason S. Ku (origamimagiro). Licencia MIT; ver THIRD_PARTY_NOTICES.md.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! Estado del barrido: lista ORDENADA con búsqueda binaria.
//!
//! Sustituye al AVL de Flat-Folder (`avl.js`). El AVL es un conjunto ordenado por un
//! comparador `comp(x, e)` que decide DÓNDE queda la sonda `x` respecto del elemento
//! `e` (negativo: a su izquierda; cero: equivalente; positivo: a su derecha), y el
//! comparador del barrido es CONTEXTUAL: depende del vértice que se procesa (`curr`).
//! Aquí el comparador llega como una clausura `cmp(e) = comp(x, e)` que captura la
//! sonda y el contexto; la lista guarda los elementos en el orden del barrido.
//!
//! Con un comparador coherente (monótono sobre la lista: primero los `e` con
//! `cmp > 0`, luego los `cmp == 0`, luego los `cmp < 0`) las búsquedas binarias dan lo
//! mismo que el recorrido del AVL: `insert` devuelve el equivalente si existe, `next` es
//! el menor elemento estrictamente mayor que la sonda y `prev` el mayor estrictamente
//! menor. Insertar y borrar cuestan O(n) por el desplazamiento del vector, pero n es el
//! número de segmentos que cruzan la línea de barrido (pequeño); el AVL solo se
//! reconsiderará si el perfil lo pide (decisión del design).

/// Lista ordenada de elementos con búsqueda binaria por comparador contextual.
pub struct SweepStatus<T: Copy> {
    items: Vec<T>,
}

impl<T: Copy> Default for SweepStatus<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy> SweepStatus<T> {
    pub fn new() -> Self {
        SweepStatus { items: Vec::new() }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Los elementos en el orden del barrido.
    pub fn as_slice(&self) -> &[T] {
        &self.items
    }

    /// `[lo, hi)`: los elementos equivalentes a la sonda (`lo` = índice del primero que
    /// NO queda a su izquierda; `hi` = índice del primero estrictamente a su derecha).
    fn bounds(&self, mut cmp: impl FnMut(&T) -> i32) -> (usize, usize) {
        let lo = self.items.partition_point(|e| cmp(e) > 0);
        let hi = self.items.partition_point(|e| cmp(e) >= 0).max(lo);
        (lo, hi)
    }

    /// Añade `x`, o devuelve el elemento equivalente si ya hay uno (como `AVL.insert`).
    pub fn insert(&mut self, x: T, cmp: impl FnMut(&T) -> i32) -> Option<T> {
        let (lo, hi) = self.bounds(cmp);
        if lo < hi {
            return Some(self.items[lo]);
        }
        self.items.insert(lo, x);
        None
    }

    /// Menor elemento estrictamente mayor que la sonda (`AVL.next`).
    pub fn next(&self, cmp: impl FnMut(&T) -> i32) -> Option<T> {
        let (_, hi) = self.bounds(cmp);
        self.items.get(hi).copied()
    }

    /// Mayor elemento estrictamente menor que la sonda (`AVL.prev`).
    pub fn prev(&self, cmp: impl FnMut(&T) -> i32) -> Option<T> {
        let (lo, _) = self.bounds(cmp);
        lo.checked_sub(1).map(|i| self.items[i])
    }

    /// Quita y devuelve el equivalente de la sonda (`AVL.remove`).
    pub fn remove(&mut self, cmp: impl FnMut(&T) -> i32) -> Option<T> {
        let (lo, hi) = self.bounds(cmp);
        if lo < hi {
            Some(self.items.remove(lo))
        } else {
            None
        }
    }

    /// Quita y devuelve el menor elemento estrictamente mayor que la sonda.
    pub fn remove_next(&mut self, cmp: impl FnMut(&T) -> i32) -> Option<T> {
        let (_, hi) = self.bounds(cmp);
        if hi < self.items.len() {
            Some(self.items.remove(hi))
        } else {
            None
        }
    }

    /// Quita y devuelve el mayor elemento estrictamente menor que la sonda.
    pub fn remove_prev(&mut self, cmp: impl FnMut(&T) -> i32) -> Option<T> {
        let (lo, _) = self.bounds(cmp);
        lo.checked_sub(1).map(|i| self.items.remove(i))
    }
}
