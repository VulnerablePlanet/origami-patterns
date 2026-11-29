// Port a Rust de Flat-Folder (https://github.com/origamimagiro/flat-folder), commit
// d50004815fb738d009e5b87b2307fbaefa717ef0. Origen: constraints.js, conversion.js (ExE/ExF_fill_BT, FC_BF_BI_BT_2_CC, FC_CF_CC_Bf_2_Bt3)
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

//! Restricciones taco-taco, taco-tortilla, tortilla-tortilla y transitividad (F1-B).
//!
//! # Tablas
//!
//! Cada tipo de restricción fija sobre `n` pares de caras un conjunto de tuplas VÁLIDAS
//! (`n` variables, valores `1` = «la primera cara de la pareja encima» y `2` = «debajo»):
//! taco-taco 16 de 64 (`n = 6`), taco-tortilla 2 de 4 (`n = 2`), tortilla-tortilla 2 de 4 y
//! transitividad 6 de 8 (`n = 3`). Son TUPLAS por restricción, no «estados» del papel. De la
//! tabla de tuplas se precomputa, por código en base 3 (`0` = sin asignar; hasta 729
//! entradas), qué se deduce de una asignación parcial: conflicto, viva, muerta o un conjunto
//! de variables forzadas ([`Implied`]). Las tablas se construyen una vez (`OnceLock`).
//!
//! # Restricciones
//!
//! Se guardan UNA vez en arrays planos (`[u32; 4]`, `[u32; 3]`, `[u32; 4]`: caras de la
//! restricción) y un CSR variable -> restricciones por tipo. La transitividad NO se almacena:
//! se genera al vuelo por par ([`TransitivityScratch`]), como en Flat-Folder.
//!
//! # Desviaciones del original
//!
//! * Los `Set` de JS que dedupican y a la vez fijan el orden de inserción (`ExE`, `ExF`) se
//!   sustituyen por vectores con clave y número de secuencia: mismo orden, sin tablas hash.
//! * Las etiquetas de las componentes de taco-tortilla (`CC`) son la cara menor de la
//!   componente (el original numera por orden de inserción): solo importa la igualdad.
//! * Una restricción cuyo par no es una variable es un [`ConstraintError`] (en el original,
//!   un `TypeError` tras un `debugger`).

use std::collections::BTreeSet;
use std::sync::OnceLock;

use crate::flat_layers::math::unpair_key;
use crate::flat_layers::variables::{check_overlap, variable_index};
use crate::flat_layers::OverlayGraph;

/// Tipo de restricción; el discriminante es el índice de `CON.T` de Flat-Folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConstraintType {
    TacoTaco = 0,
    TacoTortilla = 1,
    TortillaTortilla = 2,
    Transitivity = 3,
}

/// Los cuatro tipos, en el orden de `CON.types`.
pub const CONSTRAINT_TYPES: [ConstraintType; 4] = [
    ConstraintType::TacoTaco,
    ConstraintType::TacoTortilla,
    ConstraintType::TortillaTortilla,
    ConstraintType::Transitivity,
];

/// Qué se deduce de una asignación parcial de las variables de una restricción.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Implied {
    /// Ninguna completación es válida.
    Conflict,
    /// Hay completaciones válidas pero no todas lo son y nada queda forzado.
    Alive,
    /// Toda completación es válida: la restricción ya no puede fallar.
    Dead,
    /// Variables forzadas: `(índice de la variable en la restricción, valor 1 o 2)`.
    Forced(Vec<(u8, u8)>),
}

static CONFLICT: Implied = Implied::Conflict;

/// Tuplas válidas de cada tipo (`CON.valid`): un dígito por par, `1` = la primera cara del
/// par encima de la segunda, `2` = debajo.
const VALID: [&[&str]; 4] = [
    &[
        "111112", "111121", "111222", "112111", "121112", "121222", "122111", "122212", "211121",
        "211222", "212111", "212221", "221222", "222111", "222212", "222221",
    ],
    &["12", "21"],
    &["11", "22"],
    &["112", "121", "122", "211", "212", "221"],
];

/// Tabla de una restricción.
#[derive(Debug)]
pub struct ConstraintTable {
    n: usize,
    valid: &'static [&'static str],
    implied: Vec<Implied>,
}

impl ConstraintTable {
    /// `CON.build` de Flat-Folder para un tipo: por nivel de variables sin asignar, qué se
    /// deduce de cada tupla parcial a partir de lo que se deduce con una variable menos.
    fn build(valid: &'static [&'static str]) -> ConstraintTable {
        let n = valid[0].len();
        let size = 3usize.pow(n as u32);
        let pow3: Vec<usize> = (0..n).map(|j| 3usize.pow(j as u32)).collect();
        let digit = |code: usize, j: usize| (code / pow3[j]) % 3;
        let zeros = |code: usize| (0..n).filter(|&j| digit(code, j) == 0).count();
        let mut implied = vec![Implied::Conflict; size];
        for k in valid {
            let code: usize =
                k.bytes().enumerate().map(|(j, c)| (c - b'0') as usize * pow3[j]).sum();
            implied[code] = Implied::Dead;
        }
        for level in 1..=n {
            for code in 0..size {
                if zeros(code) != level {
                    continue;
                }
                let (mut forced, mut conflict, mut dead) = (Vec::new(), true, true);
                for j in 0..n {
                    if digit(code, j) != 0 {
                        continue;
                    }
                    let mut possible = 0u8;
                    for c in 1..=2usize {
                        let state = &implied[code + c * pow3[j]];
                        if *state != Implied::Dead {
                            dead = false;
                        }
                        if *state != Implied::Conflict {
                            possible |= c as u8;
                        }
                    }
                    if possible != 0 {
                        conflict = false;
                        if possible < 3 {
                            forced.push((j as u8, possible));
                        }
                    }
                }
                implied[code] = if conflict {
                    Implied::Conflict
                } else if !forced.is_empty() {
                    Implied::Forced(forced)
                } else if dead {
                    Implied::Dead
                } else {
                    Implied::Alive
                };
            }
        }
        ConstraintTable { n, valid, implied }
    }

    /// Número de variables (pares) de la restricción.
    pub fn arity(&self) -> usize {
        self.n
    }
    /// `(tuplas válidas, tuplas posibles)`: p. ej. taco-taco `(16, 64)`.
    pub fn valid_tuple_count(&self) -> (usize, usize) {
        (self.valid.len(), 1usize << self.n)
    }
    /// Código en base 3 de una tupla (`0` sin asignar, `1`, `2`); la posición 0 pesa 1.
    pub fn code(&self, tuple: &[u8]) -> usize {
        tuple.iter().rev().fold(0usize, |acc, &d| acc * 3 + d as usize)
    }
    /// Qué se deduce de la tupla (parcial o completa) con ese código. Un código fuera de
    /// rango es un conflicto.
    pub fn implied(&self, code: usize) -> &Implied {
        self.implied.get(code).unwrap_or(&CONFLICT)
    }
}

/// La tabla del tipo (se construye la primera vez).
pub fn table(ty: ConstraintType) -> &'static ConstraintTable {
    static TABLES: OnceLock<Vec<ConstraintTable>> = OnceLock::new();
    &TABLES.get_or_init(|| VALID.iter().map(|v| ConstraintTable::build(v)).collect())[ty as usize]
}

/// `CON.pair_maps`: los pares de caras (sin ordenar) de una restricción con las caras `f`.
/// Si `f` tiene menos caras de las que el tipo necesita, devuelve vacío.
pub fn constraint_pairs(ty: ConstraintType, f: &[u32]) -> Vec<(u32, u32)> {
    match (ty, f) {
        (ConstraintType::TacoTaco, &[a, b, c, d, ..]) => {
            vec![(a, b), (c, d), (c, b), (a, d), (a, c), (b, d)]
        }
        (ConstraintType::TacoTortilla, &[a, b, c, ..]) => vec![(a, c), (c, b)],
        (ConstraintType::TortillaTortilla, &[a, b, c, d, ..]) => vec![(a, c), (b, d)],
        (ConstraintType::Transitivity, &[a, b, c, ..]) => vec![(a, b), (b, c), (c, a)],
        _ => Vec::new(),
    }
}

/// Error al construir las restricciones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstraintError {
    /// Un par de caras de una restricción no es una variable (no se solapan).
    MissingVariable { ty: ConstraintType, faces: Vec<u32> },
    /// Un índice de arista, cara o celda fuera de rango en el grafo.
    BadIndex,
}

/// Restricciones no transitivas, en arrays planos con CSR variable -> restricciones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Constraints {
    pub taco_taco: Vec<[u32; 4]>,
    pub taco_tortilla: Vec<[u32; 3]>,
    pub tortilla_tortilla: Vec<[u32; 4]>,
    csr: [Csr; 3],
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Csr {
    offsets: Vec<u32>,
    items: Vec<u32>,
}

/// Número de restricciones de cada tipo (las cifras `taco-taco`, `taco-tortilla` y
/// `tortilla-tortilla` del CSV de Flat-Folder).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConstraintCounts {
    pub taco_taco: usize,
    pub taco_tortilla: usize,
    pub tortilla_tortilla: usize,
}

impl Constraints {
    pub fn counts(&self) -> ConstraintCounts {
        ConstraintCounts {
            taco_taco: self.taco_taco.len(),
            taco_tortilla: self.taco_tortilla.len(),
            tortilla_tortilla: self.tortilla_tortilla.len(),
        }
    }
    /// Índices (en el array del tipo) de las restricciones que contienen la variable `var`,
    /// en orden de creación. Vacío para `Transitivity`.
    pub fn of_variable(&self, ty: ConstraintType, var: usize) -> &[u32] {
        let Some(csr) = self.csr.get(ty as usize) else { return &[] };
        match (csr.offsets.get(var), csr.offsets.get(var + 1)) {
            (Some(&a), Some(&b)) => &csr.items[a as usize..b as usize],
            _ => &[],
        }
    }
    /// Las caras de la restricción `k` del tipo `ty` (vacío para `Transitivity` o fuera de rango).
    pub fn faces(&self, ty: ConstraintType, k: usize) -> &[u32] {
        match ty {
            ConstraintType::TacoTaco => self.taco_taco.get(k).map_or(&[][..], |f| &f[..]),
            ConstraintType::TacoTortilla => self.taco_tortilla.get(k).map_or(&[][..], |f| &f[..]),
            ConstraintType::TortillaTortilla => {
                self.tortilla_tortilla.get(k).map_or(&[][..], |f| &f[..])
            }
            ConstraintType::Transitivity => &[],
        }
    }
}

/// Pares (clave, secuencia) sin repetir la clave, ordenados por clave primaria y por orden
/// de primera aparición: lo que en JS da un `Set` por arista (`ExE`, `ExF`).
fn first_seen_order(mut triples: Vec<(u32, u32, u64)>) -> Vec<(u32, u32)> {
    triples.sort_unstable();
    triples.dedup_by(|b, a| a.0 == b.0 && a.1 == b.1);
    triples.sort_unstable_by_key(|&(a, _, seq)| (a, seq));
    triples.into_iter().map(|(a, b, _)| (a, b)).collect()
}

fn add(c: &mut Constraints, ty: ConstraintType, f: &[u32]) {
    match ty {
        ConstraintType::TacoTaco => c.taco_taco.push([f[0], f[1], f[2], f[3]]),
        ConstraintType::TacoTortilla => c.taco_tortilla.push([f[0], f[1], f[2]]),
        ConstraintType::TortillaTortilla => c.tortilla_tortilla.push([f[0], f[1], f[2], f[3]]),
        ConstraintType::Transitivity => {}
    }
}

/// `ExE_fill_BT`: restricciones por pares de aristas que se solapan en un segmento.
fn fill_edge_edge(
    g: &OverlayGraph,
    bf: &[u64],
    out: &mut Constraints,
) -> Result<(), ConstraintError> {
    let ef = &g.edges_faces;
    let mut triples = Vec::new();
    let mut seq = 0u64;
    for edges in &g.segments_edges {
        for (j, &v1) in edges.iter().enumerate() {
            for &v2 in &edges[j + 1..] {
                if v1 == v2 {
                    continue;
                }
                if v1 >= ef.len() || v2 >= ef.len() {
                    return Err(ConstraintError::BadIndex);
                }
                let (a, b) = if v1 < v2 { (v1, v2) } else { (v2, v1) };
                triples.push((a as u32, b as u32, seq));
                seq += 1;
            }
        }
    }
    for (e1, e2) in first_seen_order(triples) {
        let (fa, fb) = (&ef[e1 as usize], &ef[e2 as usize]);
        if fa.len() != 2 || fb.len() != 2 {
            continue;
        }
        let (f1, f2, f3, f4) = (fa[0], fa[1], fb[0], fb[1]);
        // DESVIACIÓN del original: dos aristas que separan el MISMO par de caras son trozos de
        // un solo pliegue (un vértice recto de grado 2 a mitad del pliegue, que es como salen
        // los pliegues de un patrón importado) y entre sí no imponen nada. Flat-Folder las
        // empareja igualmente, saca una restricción con una cara repetida y revienta con un
        // `TypeError` al buscar la variable del par (f, f).
        if (f1 == f3 && f2 == f4) || (f1 == f4 && f2 == f3) {
            continue;
        }
        let ov = |a: usize, b: usize| check_overlap(bf, a, b) as u8;
        let choice = (ov(f1, f2) << 2) | (ov(f1, f3) << 1) | ov(f1, f4);
        let u = |x: usize| x as u32;
        let (ty, faces): (ConstraintType, [u32; 4]) = match choice {
            0 => (ConstraintType::TacoTortilla, [u(f3), u(f4), u(f2), 0]),
            1 => (ConstraintType::TortillaTortilla, [u(f1), u(f2), u(f4), u(f3)]),
            2 => (ConstraintType::TortillaTortilla, [u(f1), u(f2), u(f3), u(f4)]),
            3 => (ConstraintType::TacoTortilla, [u(f3), u(f4), u(f1), 0]),
            5 => (ConstraintType::TacoTortilla, [u(f1), u(f2), u(f4), 0]),
            6 => (ConstraintType::TacoTortilla, [u(f1), u(f2), u(f3), 0]),
            7 => (ConstraintType::TacoTaco, [u(f1), u(f2), u(f3), u(f4)]),
            _ => continue, // 100: la arista de una cara no solapa con la otra
        };
        add(out, ty, &faces);
    }
    Ok(())
}

/// `ExF_fill_BT`: restricciones por arista cuyo segmento separa dos celdas con una cara común.
fn fill_edge_face(
    g: &OverlayGraph,
    bf: &[u64],
    out: &mut Constraints,
) -> Result<(), ConstraintError> {
    let ef = &g.edges_faces;
    let mut triples = Vec::new();
    let mut seq = 0u64;
    for (i, cells) in g.segments_cells.iter().enumerate() {
        if cells.len() != 2 {
            continue;
        }
        let (Some(cf1), Some(cf2)) = (g.cells_faces.get(cells[0]), g.cells_faces.get(cells[1]))
        else {
            return Err(ConstraintError::BadIndex);
        };
        let first: BTreeSet<usize> = cf1.iter().copied().collect();
        let common: Vec<usize> = cf2.iter().copied().filter(|f| first.contains(f)).collect();
        let Some(edges) = g.segments_edges.get(i) else { return Err(ConstraintError::BadIndex) };
        for &ei in edges {
            if ei >= ef.len() {
                return Err(ConstraintError::BadIndex);
            }
            for &fi in &common {
                triples.push((ei as u32, fi as u32, seq));
                seq += 1;
            }
        }
    }
    for (e, f3) in first_seen_order(triples) {
        let faces = &ef[e as usize];
        if faces.len() != 2 {
            continue;
        }
        let (f1, f2, f3) = (faces[0], faces[1], f3 as usize);
        if f1 == f3 || f2 == f3 {
            continue;
        }
        let u = |x: usize| x as u32;
        if check_overlap(bf, f1, f2) {
            add(out, ConstraintType::TacoTortilla, &[u(f1), u(f2), u(f3)]);
        } else {
            add(out, ConstraintType::TortillaTortilla, &[u(f1), u(f2), u(f3), u(f3)]);
        }
    }
    Ok(())
}

/// CSR variable -> restricciones de un tipo; falla si algún par no es una variable.
fn build_csr<const N: usize>(
    ty: ConstraintType,
    list: &[[u32; N]],
    bf: &[u64],
) -> Result<Csr, ConstraintError> {
    let mut entries: Vec<(u32, u32)> = Vec::with_capacity(list.len() * table(ty).arity());
    for (k, faces) in list.iter().enumerate() {
        for (a, b) in constraint_pairs(ty, faces) {
            let var = variable_index(bf, a as usize, b as usize)
                .ok_or_else(|| ConstraintError::MissingVariable { ty, faces: faces.to_vec() })?;
            entries.push((var as u32, k as u32));
        }
    }
    entries.sort_unstable();
    let mut offsets = vec![0u32; bf.len() + 1];
    for &(var, _) in &entries {
        offsets[var as usize + 1] += 1;
    }
    for i in 0..bf.len() {
        offsets[i + 1] += offsets[i];
    }
    Ok(Csr { offsets, items: entries.into_iter().map(|(_, k)| k).collect() })
}

/// `BF_BI_EF_SE_CF_SC_2_BT`: restricciones taco-taco, taco-tortilla y tortilla-tortilla.
///
/// Primero las de arista contra arista, luego las de arista contra cara, en el orden del
/// original (el orden de cada lista es el de propagación). Un par de caras de una
/// restricción que no es variable es un error, no un pánico.
pub fn build_constraints(g: &OverlayGraph, bf: &[u64]) -> Result<Constraints, ConstraintError> {
    let mut c = Constraints {
        taco_taco: Vec::new(),
        taco_tortilla: Vec::new(),
        tortilla_tortilla: Vec::new(),
        csr: [Csr::default(), Csr::default(), Csr::default()],
    };
    fill_edge_edge(g, bf, &mut c)?;
    fill_edge_face(g, bf, &mut c)?;
    c.csr = [
        build_csr(ConstraintType::TacoTaco, &c.taco_taco, bf)?,
        build_csr(ConstraintType::TacoTortilla, &c.taco_tortilla, bf)?,
        build_csr(ConstraintType::TortillaTortilla, &c.tortilla_tortilla, bf)?,
    ];
    Ok(c)
}

/// Componentes por cara de la relación «taco-tortilla con la cara `c`» (`CC` de Flat-Folder):
/// `CC[c]` une las caras `a`, `b` de cada restricción taco-tortilla `[a, b, c]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TacoTortillaComponents {
    offsets: Vec<u32>,
    faces: Vec<u32>,
    labels: Vec<u32>,
}

impl TacoTortillaComponents {
    /// Componente de la cara `f` en `CC[c]`, si participa.
    pub fn get(&self, c: usize, f: usize) -> Option<u32> {
        let (a, b) = (*self.offsets.get(c)? as usize, *self.offsets.get(c + 1)? as usize);
        let f = u32::try_from(f).ok()?;
        let i = self.faces[a..b].binary_search(&f).ok()?;
        Some(self.labels[a + i])
    }
}

/// `FC_BF_BI_BT_2_CC`. Las etiquetas son la cara menor de cada componente.
pub fn taco_tortilla_components(c: &Constraints, faces: usize) -> TacoTortillaComponents {
    let mut edges: Vec<(u32, u32, u32)> = c
        .taco_tortilla
        .iter()
        .filter(|f| f.iter().all(|&x| (x as usize) < faces))
        .map(|&[a, b, c3]| (c3, a, b))
        .collect();
    edges.sort_unstable();
    let mut out = TacoTortillaComponents {
        offsets: Vec::with_capacity(faces + 1),
        faces: Vec::new(),
        labels: Vec::new(),
    };
    let mut at = 0usize;
    for cface in 0..faces as u32 {
        out.offsets.push(out.faces.len() as u32);
        let start = at;
        while at < edges.len() && edges[at].0 == cface {
            at += 1;
        }
        let group = &edges[start..at];
        if group.is_empty() {
            continue;
        }
        let mut nodes: Vec<u32> = group.iter().flat_map(|&(_, a, b)| [a, b]).collect();
        nodes.sort_unstable();
        nodes.dedup();
        let mut parent: Vec<usize> = (0..nodes.len()).collect();
        fn root(parent: &mut [usize], mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }
        let pos = |f: u32| nodes.binary_search(&f).unwrap_or(0);
        for &(_, a, b) in group {
            let (ra, rb) = (root(&mut parent, pos(a)), root(&mut parent, pos(b)));
            // El menor índice (= la cara menor) se queda de raíz: etiqueta estable.
            if ra < rb {
                parent[rb] = ra;
            } else if rb < ra {
                parent[ra] = rb;
            }
        }
        for i in 0..nodes.len() {
            let r = root(&mut parent, i);
            out.faces.push(nodes[i]);
            out.labels.push(nodes[r]);
        }
    }
    out.offsets.push(out.faces.len() as u32);
    out
}

/// Memoria de trabajo reutilizable para generar las transitividades de un par.
#[derive(Debug, Clone)]
pub struct TransitivityScratch {
    cell_stamp: Vec<u32>,
    face_stamp: Vec<u32>,
    epoch: u32,
    third: Vec<u32>,
}

impl TransitivityScratch {
    pub fn new(faces: usize, cells: usize) -> Self {
        TransitivityScratch {
            cell_stamp: vec![0; cells],
            face_stamp: vec![0; faces],
            epoch: 0,
            third: Vec::new(),
        }
    }

    fn next_epoch(&mut self) -> u32 {
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            self.cell_stamp.iter_mut().for_each(|s| *s = 0);
            self.face_stamp.iter_mut().for_each(|s| *s = 0);
            self.epoch = 1;
        }
        self.epoch
    }

    /// `FC_CF_CC_Bf_2_Bt3`: las terceras caras `f3` de las transitividades del par `(f1, f2)`,
    /// en orden de primera aparición. `out` recibe las que sobreviven a la reducción por `cc`
    /// (todas si `cc` es `None`). Devuelve cuántas había antes de reducir.
    pub fn third_faces(
        &mut self,
        fc: &[Vec<usize>],
        cf: &[Vec<usize>],
        cc: Option<&TacoTortillaComponents>,
        f1: usize,
        f2: usize,
        out: &mut Vec<u32>,
    ) -> usize {
        out.clear();
        let (Some(cells1), Some(cells2)) = (fc.get(f1), fc.get(f2)) else { return 0 };
        let e = self.next_epoch();
        for &c in cells1 {
            if let Some(s) = self.cell_stamp.get_mut(c) {
                *s = e;
            }
        }
        self.third.clear();
        for &c in cells2 {
            if self.cell_stamp.get(c) != Some(&e) {
                continue;
            }
            for &f3 in cf.get(c).into_iter().flatten() {
                if f3 == f1 || f3 == f2 {
                    continue;
                }
                if let Some(s) = self.face_stamp.get_mut(f3) {
                    if *s != e {
                        *s = e;
                        self.third.push(f3 as u32);
                    }
                }
            }
        }
        let all = self.third.len();
        match cc {
            None => out.extend_from_slice(&self.third),
            Some(cc) => {
                let (c12, c21) = (cc.get(f1, f2), cc.get(f2, f1));
                for &f3 in &self.third {
                    let f3 = f3 as usize;
                    let c31 = cc.get(f3, f1);
                    let removed = (c12.is_some() && c12 == cc.get(f1, f3))
                        || (c21.is_some() && c21 == cc.get(f2, f3))
                        || (c31.is_some() && c31 == cc.get(f3, f2));
                    if !removed {
                        out.push(f3 as u32);
                    }
                }
            }
        }
        all
    }
}

/// Cifras de transitividad ANTES de dividir entre 3 (cada terna se cuenta desde sus tres
/// pares): el CSV publica `all / 3` y `reduced / 3`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransitivityCount {
    pub all: u64,
    pub reduced: u64,
}

impl TransitivityCount {
    /// Ternas de transitividad (la columna `transitivity` del CSV).
    pub fn triples(&self) -> u64 {
        self.all / 3
    }
    /// Ternas tras la reducción por taco-tortilla (columna `reduced_trans`).
    pub fn reduced_triples(&self) -> u64 {
        self.reduced / 3
    }
}

/// Cuenta las transitividades AL VUELO (sin almacenarlas). `cc = None` no reduce
/// (`reduced == all`).
pub fn count_transitivity(
    bf: &[u64],
    g: &OverlayGraph,
    cc: Option<&TacoTortillaComponents>,
) -> TransitivityCount {
    let mut scratch = TransitivityScratch::new(g.faces_cells.len(), g.cells_points.len());
    let mut out = Vec::new();
    let mut count = TransitivityCount { all: 0, reduced: 0 };
    for &k in bf {
        let (a, b) = unpair_key(k);
        count.all += scratch.third_faces(
            &g.faces_cells,
            &g.cells_faces,
            cc,
            a as usize,
            b as usize,
            &mut out,
        ) as u64;
        count.reduced += out.len() as u64;
    }
    count
}

/// Enumera AL VUELO las transitividades `(f1, f2, f3)`: por cada variable en orden, las
/// terceras caras (reducidas por `cc` si se da). Devuelve el número de ternas visitadas
/// (cada terna sale una vez por cada uno de sus tres pares).
pub fn for_each_transitivity(
    bf: &[u64],
    g: &OverlayGraph,
    cc: Option<&TacoTortillaComponents>,
    mut visit: impl FnMut(u32, u32, u32),
) -> u64 {
    let mut scratch = TransitivityScratch::new(g.faces_cells.len(), g.cells_points.len());
    let mut out = Vec::new();
    let mut n = 0u64;
    for &k in bf {
        let (a, b) = unpair_key(k);
        scratch.third_faces(&g.faces_cells, &g.cells_faces, cc, a as usize, b as usize, &mut out);
        for &f3 in &out {
            visit(a, b, f3);
        }
        n += out.len() as u64;
    }
    n
}
