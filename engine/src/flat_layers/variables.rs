// Port a Rust de Flat-Folder (https://github.com/origamimagiro/flat-folder), commit
// d50004815fb738d009e5b87b2307fbaefa717ef0. Origen: conversion.js (EF_SP_SE_CP_CF_2_BF, check_overlap), constraints.js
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

//! Variables del solver: un booleano por par de caras solapadas (F1-B, `EF_SP_SE_CP_CF_2_BF`).
//!
//! `BF` es el vector ORDENADO de claves de par (`pair_key`: `(menor << 32) | mayor`); el
//! índice de una variable es su posición en `BF` y se busca por búsqueda binaria (Flat-Folder
//! usa un `Map` de cadenas, `BI`). Ordenar claves es ordenar pares NUMÉRICAMENTE; el original
//! las ordena como cadenas. Cambia el orden de las variables, no su número.

use std::collections::{BTreeMap, BTreeSet};

use crate::flat_layers::math::{order_pair, pair_key};
use crate::flat_layers::OverlayGraph;

/// `EF_SP_SE_CP_CF_2_BF`: los pares de caras que se solapan en alguna celda, ordenados.
///
/// Recorre las celdas en anchura desde la 0: la primera aporta todos sus pares y, al cruzar
/// un segmento a una celda vecina, solo los pares de cada cara NUEVA (que cubre la vecina
/// pero no la celda de origen) con todas las caras de la vecina. Equivale a la unión de los
/// pares de cada celda alcanzable. Nunca entra en pánico: sin celdas, o con índices fuera de
/// rango, devuelve lo que alcanza.
pub fn build_variables(
    ef: &[Vec<usize>],
    sp: &[[usize; 2]],
    se: &[Vec<usize>],
    cp: &[Vec<usize>],
    cf: &[Vec<usize>],
) -> Vec<u64> {
    let mut bf: BTreeSet<u64> = BTreeSet::new();
    if cp.is_empty() || cf.is_empty() {
        return Vec::new();
    }
    // Caras de cada segmento, por el par ORDENADO de sus puntos (el último gana si se repite).
    let mut sf_map: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    for (i, vs) in sp.iter().enumerate() {
        let mut faces = Vec::new();
        for &ei in se.get(i).map(Vec::as_slice).unwrap_or(&[]) {
            faces.extend(ef.get(ei).into_iter().flatten().copied());
        }
        let key = if vs[0] < vs[1] { (vs[0], vs[1]) } else { (vs[1], vs[0]) };
        sf_map.insert(key, faces);
    }
    // Celda que recorre cada arista dirigida (v2 -> v1); su vecina al otro lado de la arista
    // (v1 -> v2) es la que recorre la contraria.
    let mut sc_map: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (i, cell) in cp.iter().enumerate() {
        let Some(&last) = cell.last() else { continue };
        let mut v1 = last;
        for &v2 in cell {
            sc_map.insert((v2, v1), i);
            v1 = v2;
        }
    }
    let to_key = |a: usize, b: usize| pair_key(a as u32, b as u32);
    let first = &cf[0];
    for j in 1..first.len() {
        for i in 0..j {
            bf.insert(to_key(first[i], first[j]));
        }
    }
    // La celda 0 se marca vista desde el principio (el original la deja sin marcar y la
    // recorre una segunda vez, sin añadir pares nuevos).
    let mut seen = vec![false; cp.len()];
    seen[0] = true;
    let mut queue = vec![0usize];
    let mut next = 0;
    while next < queue.len() {
        let ci = queue[next];
        next += 1;
        let Some(&last) = cp[ci].last() else { continue };
        let mut v1 = last;
        for &v2 in &cp[ci] {
            if let Some(&cj) = sc_map.get(&(v1, v2)) {
                if !seen[cj] {
                    seen[cj] = true;
                    queue.push(cj);
                    let (Some(fi_faces), Some(fj_faces)) = (cf.get(ci), cf.get(cj)) else {
                        v1 = v2;
                        continue;
                    };
                    let fi_set: BTreeSet<usize> = fi_faces.iter().copied().collect();
                    let fj_set: BTreeSet<usize> = fj_faces.iter().copied().collect();
                    let (lo, hi) = order_pair(v1 as u32, v2 as u32);
                    if let Some(faces) = sf_map.get(&(lo as usize, hi as usize)) {
                        for &fi in faces {
                            if fi_set.contains(&fi) || !fj_set.contains(&fi) {
                                continue;
                            }
                            for &fj in fj_faces {
                                if fi != fj {
                                    bf.insert(to_key(fi, fj));
                                }
                            }
                        }
                    }
                }
            }
            v1 = v2;
        }
    }
    bf.into_iter().collect()
}

/// [`build_variables`] sobre un [`OverlayGraph`].
pub fn variables_of(graph: &OverlayGraph) -> Vec<u64> {
    build_variables(
        &graph.edges_faces,
        &graph.segments_points,
        &graph.segments_edges,
        &graph.cells_points,
        &graph.cells_faces,
    )
}

/// Índice de la variable del par `{a, b}` (`BI.get`): búsqueda binaria en `bf`.
pub fn variable_index(bf: &[u64], a: usize, b: usize) -> Option<usize> {
    if a == b || a > u32::MAX as usize || b > u32::MAX as usize {
        return None;
    }
    bf.binary_search(&pair_key(a as u32, b as u32)).ok()
}

/// `check_overlap`: ¿se solapan las caras `a` y `b`?
pub fn check_overlap(bf: &[u64], a: usize, b: usize) -> bool {
    variable_index(bf, a, b).is_some()
}
