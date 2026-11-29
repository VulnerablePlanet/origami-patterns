// Port a Rust de Flat-Folder (https://github.com/origamimagiro/flat-folder), commit
// d50004815fb738d009e5b87b2307fbaefa717ef0. Origen: conversion.js (BF_GB_GA_GI_2_edges, CF_edges_2_CD, edges_Ff_2_FO)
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

//! Estado de capas: pilas por celda y orden por pares (F1-D).

use crate::flat_layers::math::unpair_key;
use crate::flat_layers::variables::variable_index;
use crate::flat_layers::OverlayGraph;

/// Por qué una asignación no define un estado de capas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    /// Una variable sin asignar: un estado parcial no es un estado.
    Unassigned { variable: usize },
    /// Las caras de la celda no forman un orden total (hay un ciclo dentro de la celda).
    NotTotalOrder { cell: usize },
    /// Longitudes incoherentes con el grafo.
    BadInput,
}

/// Un estado plegado: el orden por PARES de caras solapadas y, por celda, la pila resultante.
///
/// El orden global no tiene por qué ser un orden total de las caras: dos caras que no se
/// solapan no se comparan, y los estados CÍCLICOS (A sobre B en una celda, B sobre C en otra,
/// C sobre A en una tercera) son válidos; lo único que se exige es que cada celda sea un
/// orden total.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerState {
    /// `BF`: claves de par ordenadas (el índice de una variable es su posición).
    bf: Vec<u64>,
    /// Por variable: `1` = la cara menor encima de la mayor, `2` = debajo.
    orders: Vec<u8>,
    /// `CD`: por celda, sus caras de ABAJO a ARRIBA (la última es la de arriba).
    pub stacks: Vec<Vec<u32>>,
}

impl LayerState {
    /// `BF_GB_GA_GI_2_edges` + `CF_edges_2_CD`: las pilas por celda de una asignación completa.
    ///
    /// Flat-Folder ordena las caras de cada celda con `sort_by` y un comparador que, si la
    /// asignación fuera incoherente, no es un orden total (y `sort_by` puede entrar en
    /// pánico). Aquí se CALCULA el orden por rangos —cuántas caras de la celda quedan debajo de
    /// cada una— y se VERIFICA que forman una permutación: un torneo es transitivo si y solo
    /// si sus puntuaciones son todas distintas. Si no lo son, es [`StateError::NotTotalOrder`].
    pub fn from_assignment(
        g: &OverlayGraph,
        bf: &[u64],
        assignment: &[u8],
    ) -> Result<LayerState, StateError> {
        if assignment.len() != bf.len() {
            return Err(StateError::BadInput);
        }
        for (variable, &a) in assignment.iter().enumerate() {
            match a {
                0 => return Err(StateError::Unassigned { variable }),
                1 | 2 => {}
                _ => return Err(StateError::BadInput),
            }
        }
        let mut stacks = Vec::with_capacity(g.cells_faces.len());
        for (cell, faces) in g.cells_faces.iter().enumerate() {
            let n = faces.len();
            // `rank[i]` = caras de la celda por debajo de `faces[i]`.
            let mut rank = vec![0usize; n];
            for i in 0..n {
                for j in (i + 1)..n {
                    let (a, b) = (faces[i], faces[j]);
                    let var = variable_index(bf, a, b).ok_or(StateError::BadInput)?;
                    // `1` = la cara menor encima de la mayor.
                    let a_above = (assignment[var] == 1) == (a < b);
                    if a_above {
                        rank[i] += 1;
                    } else {
                        rank[j] += 1;
                    }
                }
            }
            let mut stack = vec![u32::MAX; n];
            for (i, &r) in rank.iter().enumerate() {
                match stack.get_mut(r) {
                    Some(slot) if *slot == u32::MAX => {
                        *slot = u32::try_from(faces[i]).map_err(|_| StateError::BadInput)?;
                    }
                    _ => return Err(StateError::NotTotalOrder { cell }),
                }
            }
            stacks.push(stack);
        }
        Ok(LayerState { bf: bf.to_vec(), orders: assignment.to_vec(), stacks })
    }

    /// ¿La cara `a` queda encima de la `b`? `None` si no se solapan (no hay variable).
    pub fn above(&self, a: usize, b: usize) -> Option<bool> {
        let var = variable_index(&self.bf, a, b)?;
        let o = *self.orders.get(var)?;
        Some((o == 1) == (a < b))
    }

    /// Las parejas `(a, b)` = «a encima de b», en el orden de las variables.
    pub fn edges(&self) -> Vec<(u32, u32)> {
        self.bf
            .iter()
            .zip(&self.orders)
            .map(|(&k, &o)| {
                let (lo, hi) = unpair_key(k);
                if o == 1 {
                    (lo, hi)
                } else {
                    (hi, lo)
                }
            })
            .collect()
    }

    /// ¿Las parejas de caras forman un ciclo entre celdas distintas? (Válido, solo informa.)
    pub fn has_global_cycle(&self, faces: usize) -> bool {
        let mut indegree = vec![0usize; faces];
        let mut out: Vec<Vec<usize>> = vec![Vec::new(); faces];
        for (a, b) in self.edges() {
            let (a, b) = (a as usize, b as usize);
            if a >= faces || b >= faces {
                return false;
            }
            out[a].push(b);
            indegree[b] += 1;
        }
        let mut ready: Vec<usize> = (0..faces).filter(|&f| indegree[f] == 0).collect();
        let mut visited = 0usize;
        while let Some(f) = ready.pop() {
            visited += 1;
            for &t in &out[f] {
                indegree[t] -= 1;
                if indegree[t] == 0 {
                    ready.push(t);
                }
            }
        }
        visited < faces
    }
}
