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

//! Estado del barrido: un árbol AVL con comparador CONTEXTUAL (port de `avl.js`).
//!
//! # Por qué un AVL y no una lista ordenada con búsqueda binaria
//!
//! El primer intento fue una lista ordenada (el design lo prefería: mismo comparador,
//! más simple). Contrastado con el JS de Flat-Folder sobre sus 741 ejemplos, 3 daban otro
//! `eps_i`: con un `eps` GRUESO (las primeras vueltas del `eps` adaptativo) el comparador
//! del barrido no es un orden total coherente, y entonces el resultado depende de la
//! FORMA del árbol (por dónde baja `path`), no solo del orden de los elementos. Para
//! reproducir `eps_i` exactamente hay que reproducir también el árbol: rotaciones,
//! intercambio de contenidos al borrar y lista de nodos libres, tal cual el original.
//!
//! El árbol es un conjunto ordenado por un comparador `comp(x, e)` que decide dónde queda
//! la sonda `x` respecto del elemento `e` (negativo: a su izquierda; cero: equivalente;
//! positivo: a su derecha). Aquí el comparador llega como una clausura `cmp(e) = comp(x, e)`
//! que captura la sonda y el contexto (el vértice en curso del barrido).

/// Marca de «sin nodo» (el `undefined` del original).
const NIL: usize = usize::MAX;

/// Hijos: izquierdo (0) y derecho (1). `r ^ 1` es el lado opuesto.
const L: usize = 0;
const R: usize = 1;

#[derive(Clone, Copy)]
struct Node<T> {
    /// Hijos `[izquierdo, derecho]`; en un nodo libre, `child[R]` es el siguiente libre.
    child: [usize; 2],
    x: Option<T>,
    h: i32,
}

/// Conjunto ordenado (AVL) con comparador contextual.
pub struct SweepStatus<T: Copy> {
    nodes: Vec<Node<T>>,
    root: usize,
    free: usize,
    n: usize,
}

impl<T: Copy> Default for SweepStatus<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy> SweepStatus<T> {
    pub fn new() -> Self {
        SweepStatus { nodes: Vec::new(), root: NIL, free: NIL, n: 0 }
    }

    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    fn height(&self, i: usize) -> i32 {
        if i == NIL {
            0
        } else {
            self.nodes[i].h
        }
    }

    fn skew(&self, i: usize) -> i32 {
        self.height(self.nodes[i].child[R]) - self.height(self.nodes[i].child[L])
    }

    fn update(&mut self, i: usize) {
        let hl = self.height(self.nodes[i].child[L]);
        let hr = self.height(self.nodes[i].child[R]);
        self.nodes[i].h = 1 + if hl < hr { hr } else { hl };
    }

    fn obtain(&mut self) -> usize {
        self.n += 1;
        if self.free != NIL {
            let i = self.free;
            self.free = self.nodes[i].child[R];
            self.nodes[i].child[R] = NIL;
            i
        } else {
            self.nodes.push(Node { child: [NIL, NIL], x: None, h: 0 });
            self.nodes.len() - 1
        }
    }

    fn release(&mut self, i: usize) {
        self.n -= 1;
        self.nodes[i] = Node { child: [NIL, self.free], x: None, h: 0 };
        self.free = i;
    }

    /// Rotación del original: intercambia los CONTENIDOS de los nodos para que `d` siga
    /// siendo la raíz del subárbol.
    fn rotate(&mut self, d: usize, r: usize, l: usize) {
        let b = self.nodes[d].child[l];
        let e = self.nodes[d].child[r];
        let dx = self.nodes[d].x;
        let a = self.nodes[b].child[l];
        let c = self.nodes[b].child[r];
        let bx = self.nodes[b].x;
        self.nodes[b].child[l] = c;
        self.nodes[b].child[r] = e;
        self.nodes[b].x = dx;
        self.nodes[d].child[l] = a;
        self.nodes[d].child[r] = b;
        self.nodes[d].x = bx;
        self.update(b);
        self.update(d);
    }

    /// Restablece la propiedad AVL en todos los nodos de `path` (de abajo arriba).
    fn maintain(&mut self, path: &mut Vec<usize>) {
        while let Some(i) = path.pop() {
            self.update(i);
            let s = self.skew(i);
            for (t, r, l) in [(1, R, L), (-1, L, R)] {
                if s != 2 * t {
                    continue;
                }
                let j = self.nodes[i].child[r];
                if self.skew(j) == -t {
                    self.rotate(j, r, l);
                }
                self.rotate(i, l, r);
            }
        }
    }

    /// Camino desde la raíz hasta el equivalente de la sonda, o hasta su posible padre.
    fn path(&self, mut cmp: impl FnMut(&T) -> i32) -> Vec<usize> {
        let mut p = Vec::new();
        if self.root == NIL {
            return p;
        }
        let mut i = self.root;
        loop {
            p.push(i);
            let c = match &self.nodes[i].x {
                Some(x) => cmp(x),
                None => 0,
            };
            i = self.nodes[i].child[if c < 0 { L } else { R }];
            if c == 0 || i == NIL {
                break;
            }
        }
        p
    }

    /// Convierte `path` (que termina en `i`) en el camino a su sucesor del lado `r`.
    fn adj(&self, path: &mut Vec<usize>, r: usize) {
        let Some(&top) = path.last() else {
            return;
        };
        let mut i = top;
        let mut j = self.nodes[i].child[r];
        if j == NIL {
            path.pop();
            while let Some(p) = path.pop() {
                if self.nodes[p].child[r] != i {
                    path.push(p);
                    break;
                }
                i = p;
            }
        } else {
            while j != NIL {
                path.push(j);
                j = self.nodes[j].child[r ^ 1];
            }
        }
    }

    /// Añade `x`, o devuelve el elemento equivalente si ya hay uno (`AVL.insert`).
    pub fn insert(&mut self, x: T, mut cmp: impl FnMut(&T) -> i32) -> Option<T> {
        let i = self.obtain();
        let mut p = self.path(&mut cmp);
        if p.is_empty() {
            self.root = i;
        } else {
            let last = p[p.len() - 1];
            let Some(x_) = self.nodes[last].x else {
                self.release(i);
                return None;
            };
            let c = cmp(&x_);
            if c == 0 {
                self.release(i);
                return Some(x_);
            }
            self.nodes[last].child[if c < 0 { L } else { R }] = i;
        }
        self.nodes[i].x = Some(x);
        p.push(i);
        self.maintain(&mut p);
        None
    }

    /// Quita el último nodo de `path` (el árbol se rebalancea hacia arriba).
    fn remove_path(&mut self, mut path: Vec<usize>) {
        let Some(&top) = path.last() else {
            return;
        };
        let mut i = top;
        let mut r = L;
        let mut c = self.nodes[i].child[L];
        if c == NIL {
            r = R;
            c = self.nodes[i].child[R];
        }
        while c != NIL {
            while c != NIL {
                path.push(c);
                c = self.nodes[c].child[r ^ 1];
            }
            c = path[path.len() - 1];
            self.nodes[i].x = self.nodes[c].x;
            i = c;
            c = self.nodes[i].child[r];
        }
        path.pop();
        self.release(i);
        match path.last().copied() {
            None => self.root = NIL,
            Some(p) => {
                let side = if self.nodes[p].child[L] == i { L } else { R };
                self.nodes[p].child[side] = NIL;
                self.maintain(&mut path);
            }
        }
    }

    /// Quita y devuelve el equivalente de la sonda (`AVL.remove`).
    pub fn remove(&mut self, mut cmp: impl FnMut(&T) -> i32) -> Option<T> {
        if self.root == NIL {
            return None;
        }
        let p = self.path(&mut cmp);
        let i = *p.last()?;
        let x_ = self.nodes[i].x?;
        if cmp(&x_) != 0 {
            return None;
        }
        self.remove_path(p);
        Some(x_)
    }

    /// `AVL.next(x, r)`: con `r == R`, el menor elemento estrictamente mayor que la sonda;
    /// con `r == L`, el mayor estrictamente menor.
    fn neighbor(&self, mut cmp: impl FnMut(&T) -> i32, r: usize) -> Option<T> {
        if self.root == NIL {
            return None;
        }
        let mut p = self.path(&mut cmp);
        let i = *p.last()?;
        let x = self.nodes[i].x?;
        let c = cmp(&x);
        if c != 0 && ((r == R) == (c < 0)) {
            return Some(x);
        }
        self.adj(&mut p, r);
        let i = p.pop()?;
        self.nodes[i].x
    }

    /// Menor elemento estrictamente mayor que la sonda (`AVL.next`).
    pub fn next(&self, cmp: impl FnMut(&T) -> i32) -> Option<T> {
        self.neighbor(cmp, R)
    }

    /// Mayor elemento estrictamente menor que la sonda (`AVL.prev`).
    pub fn prev(&self, cmp: impl FnMut(&T) -> i32) -> Option<T> {
        self.neighbor(cmp, L)
    }

    fn remove_neighbor(&mut self, mut cmp: impl FnMut(&T) -> i32, r: usize) -> Option<T> {
        if self.root == NIL {
            return None;
        }
        let mut p = self.path(&mut cmp);
        let mut i = *p.last()?;
        let x = self.nodes[i].x?;
        let c = cmp(&x);
        if !(c != 0 && ((r == R) == (c < 0))) {
            self.adj(&mut p, r);
            i = p.pop()?;
            p.push(i);
        }
        let x_ = self.nodes[i].x?;
        self.remove_path(p);
        Some(x_)
    }

    /// Quita y devuelve el menor elemento estrictamente mayor que la sonda.
    pub fn remove_next(&mut self, cmp: impl FnMut(&T) -> i32) -> Option<T> {
        self.remove_neighbor(cmp, R)
    }

    /// Quita y devuelve el mayor elemento estrictamente menor que la sonda.
    pub fn remove_prev(&mut self, cmp: impl FnMut(&T) -> i32) -> Option<T> {
        self.remove_neighbor(cmp, L)
    }

    /// Los elementos en orden (recorrido en orden del árbol).
    pub fn to_vec(&self) -> Vec<T> {
        let mut out = Vec::with_capacity(self.n);
        let mut stack: Vec<usize> = Vec::new();
        let mut cur = self.root;
        while cur != NIL || !stack.is_empty() {
            while cur != NIL {
                stack.push(cur);
                cur = self.nodes[cur].child[L];
            }
            let Some(i) = stack.pop() else {
                break;
            };
            if let Some(x) = self.nodes[i].x {
                out.push(x);
            }
            cur = self.nodes[i].child[R];
        }
        out
    }

    /// Comprueba las invariantes del árbol (tamaño, alturas y equilibrio AVL).
    pub fn is_balanced(&self) -> bool {
        fn walk<T: Copy>(s: &SweepStatus<T>, i: usize, count: &mut usize) -> Option<i32> {
            if i == NIL {
                return Some(0);
            }
            *count += 1;
            let hl = walk(s, s.nodes[i].child[L], count)?;
            let hr = walk(s, s.nodes[i].child[R], count)?;
            let h = 1 + hl.max(hr);
            ((hr - hl).abs() <= 1 && s.nodes[i].h == h).then_some(h)
        }
        let mut count = 0;
        walk(self, self.root, &mut count).is_some() && count == self.n
    }
}
