// Port a Rust de Flat-Folder (https://github.com/origamimagiro/flat-folder), commit
// d50004815fb738d009e5b87b2307fbaefa717ef0. Origen: solver.js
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

//! Propagación, inferencia y preparación del solver (F1-C): de las asignaciones M/V del patrón
//! al estado en que solo quedan por adivinar las variables que de verdad lo necesitan.
//!
//! # Qué hace cada pieza
//!
//! * [`seed_assignment`] (`EF_EA_Ff_BF_BI_2_BA0`): una variable por par de caras solapadas
//!   (valor `0` = sin asignar, `1` = la cara menor encima, `2` = debajo); cada crease M/V
//!   fija el orden de sus dos caras según el volteo de la cara (`Ff`).
//! * [`Propagator::infer`] (`infer`): qué se deduce de una restricción dada la asignación
//!   actual, con las tablas de [`crate::flat_layers::constraints`].
//! * [`Propagator::propagate`] (`propagate`): asigna una variable y cierra por anchura todo lo
//!   que se deduce; si algo choca, deshace y devuelve vacío.
//! * [`InitialAssignment`] (`initial_assignment`): el cierre de TODAS las semillas por niveles,
//!   con la trazabilidad (de qué restricción y variable salió cada una) que permite explicar un
//!   conflicto con las caras implicadas ([`Propagator::error_faces`]). Es una máquina de
//!   estados: `step(max_units)` da el mismo resultado que `step(u64::MAX)` (una unidad = una
//!   variable procesada), para que el job de F1-D pueda trocearla.
//! * [`Propagator::get_components`] (`get_components`): las variables que siguen sin asignar,
//!   agrupadas en componentes independientes (la 0 es lo ya asignado).
//!
//! # Desviaciones del original
//!
//! * `propagate` reasigna `I = false` sobre un `const` (un `TypeError` latente en JS); aquí
//!   una variable ya asignada con otro valor es un CONFLICTO (nunca ocurre con las tablas:
//!   solo fuerzan variables sin asignar).
//! * Los errores de entrada (par sin variable, vectores de longitud incoherente) son
//!   [`SolverError`], no un `TypeError`.
//! * El orden de las variables es numérico (ver `mod.rs`): cambia QUÉ asignación se explora
//!   primero y, en un conflicto, qué cadena de inferencias sale como traza, no si hay
//!   conflicto ni el número de componentes.
//! * La cifra `reduced_trans` del CSV se cuenta COMO LO HACE Flat-Folder: acumulando en
//!   `initial_assignment` y `get_components`, una vez por cada variable que se procesa
//!   ([`Propagator::trans`]); `propagate` y `error_faces` no cuentan.

use crate::cp::{CreaseAssignment, CreasePattern};
use crate::flat_layers::constraints::{
    table, ConstraintError, ConstraintType, Constraints, Implied, TacoTortillaComponents,
    TransitivityCount, TransitivityScratch, CONSTRAINT_TYPES,
};
use crate::flat_layers::math::unpair_key;
use crate::flat_layers::variables::{variable_index, variables_of};
use crate::flat_layers::OverlayGraph;
use std::collections::BTreeSet;

/// Marca de una arista de entrada para la semilla: solo importan montaña y valle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeMark {
    Mountain,
    Valley,
    Other,
}

/// Las marcas de las creases del CP, en el orden de `cp.creases` (el de `FlatInput::edges`).
pub fn marks_of_cp(cp: &CreasePattern) -> Vec<EdgeMark> {
    cp.creases
        .iter()
        .map(|c| match c.assignment {
            CreaseAssignment::Mountain => EdgeMark::Mountain,
            CreaseAssignment::Valley => EdgeMark::Valley,
            _ => EdgeMark::Other,
        })
        .collect()
}

/// Error de entrada del solver (nunca un pánico).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SolverError {
    /// Un par de caras de una restricción o de una arista M/V no es una variable.
    MissingVariable { a: u32, b: u32 },
    /// Una arista marcada M/V no separa exactamente dos caras.
    NotInteriorEdge { edge: usize },
    /// Vectores de longitud incoherente con el grafo o con las variables.
    BadInput,
}

/// Una restricción que ninguna asignación puede cumplir, con la traza que lo explica.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsatisfiable {
    /// Tipo de la restricción en conflicto.
    pub constraint: ConstraintType,
    /// Caras de la restricción en conflicto.
    pub faces: Vec<u32>,
    /// Caras implicadas en la cadena de inferencias que llevó al conflicto (ordenadas, sin
    /// repetir): contiene las de `faces` que forman un par.
    pub conflict_faces: Vec<u32>,
}

/// Por qué la preparación no llegó a un estado de búsqueda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrepareError {
    Unsatisfiable(Unsatisfiable),
    Solver(SolverError),
    Constraints(ConstraintError),
}

impl From<SolverError> for PrepareError {
    fn from(e: SolverError) -> Self {
        PrepareError::Solver(e)
    }
}

/// Lo que el solver necesita del grafo: variables, restricciones y componentes taco-tortilla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerProblem {
    /// `BF`: claves de par ordenadas; el índice de una variable es su posición.
    pub bf: Vec<u64>,
    pub constraints: Constraints,
    pub cc: TacoTortillaComponents,
}

impl LayerProblem {
    pub fn build(g: &OverlayGraph) -> Result<LayerProblem, ConstraintError> {
        let bf = variables_of(g);
        let constraints = crate::flat_layers::constraints::build_constraints(g, &bf)?;
        let cc = crate::flat_layers::constraints::taco_tortilla_components(
            &constraints,
            g.faces_cells.len(),
        );
        Ok(LayerProblem { bf, constraints, cc })
    }
}

/// `EF_EA_Ff_BF_BI_2_BA0`: la asignación de partida a partir de las creases M/V.
///
/// `marks` lleva una marca por arista de entrada y `flipped` un volteo por cara
/// (`FlatFrame::face_flipped`, el `Ff` de Flat-Folder).
pub fn seed_assignment(
    g: &OverlayGraph,
    problem: &LayerProblem,
    marks: &[EdgeMark],
    flipped: &[bool],
) -> Result<Vec<u8>, SolverError> {
    if marks.len() != g.edges_faces.len() || flipped.len() != g.faces_cells.len() {
        return Err(SolverError::BadInput);
    }
    let mut ba = vec![0u8; problem.bf.len()];
    for (edge, mark) in marks.iter().enumerate() {
        if *mark == EdgeMark::Other {
            continue;
        }
        let [a, b] = match g.edges_faces[edge][..] {
            [a, b] => [a, b],
            _ => return Err(SolverError::NotInteriorEdge { edge }),
        };
        let (f1, f2) = if a < b { (a, b) } else { (b, a) };
        let var = variable_index(&problem.bf, f1, f2)
            .ok_or(SolverError::MissingVariable { a: f1 as u32, b: f2 as u32 })?;
        let f1_flipped = *flipped.get(f1).ok_or(SolverError::BadInput)?;
        let two = (!f1_flipped && *mark == EdgeMark::Mountain)
            || (f1_flipped && *mark == EdgeMark::Valley);
        ba[var] = if two { 2 } else { 1 };
    }
    Ok(ba)
}

/// Resultado de inferir sobre una restricción.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inference {
    /// Ninguna completación válida.
    Conflict,
    /// Hay completaciones válidas y nada forzado.
    Alive,
    /// La restricción ya no puede fallar.
    Dead,
    /// Variables forzadas (están en el vector `forced` que se pasó).
    Forced,
}

/// De qué restricción y variable salió una asignación (la traza de `BP`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parent {
    /// Sin asignar todavía.
    Unset,
    /// Semilla (crease M/V).
    Root,
    /// Inferida por la restricción número `ci` (en la lista del tipo `ty`) de la variable `var`.
    From { ty: ConstraintType, var: usize, ci: usize },
}

fn flip(a: u8) -> u8 {
    match a {
        1 => 2,
        2 => 1,
        x => x,
    }
}

/// Número de caras que usa una restricción de cada tipo.
fn face_count(ty: ConstraintType) -> usize {
    match ty {
        ConstraintType::TacoTaco | ConstraintType::TortillaTortilla => 4,
        ConstraintType::TacoTortilla | ConstraintType::Transitivity => 3,
    }
}

/// `CON.pair_maps` sin reservar memoria.
fn pairs_of(ty: ConstraintType, f: &[u32]) -> Option<([(u32, u32); 6], usize)> {
    let mut out = [(0u32, 0u32); 6];
    let n = match (ty, f) {
        (ConstraintType::TacoTaco, &[a, b, c, d, ..]) => {
            out = [(a, b), (c, d), (c, b), (a, d), (a, c), (b, d)];
            6
        }
        (ConstraintType::TacoTortilla, &[a, b, c, ..]) => {
            out[0] = (a, c);
            out[1] = (c, b);
            2
        }
        (ConstraintType::TortillaTortilla, &[a, b, c, d, ..]) => {
            out[0] = (a, c);
            out[1] = (b, d);
            2
        }
        (ConstraintType::Transitivity, &[a, b, c, ..]) => {
            out[0] = (a, b);
            out[1] = (b, c);
            out[2] = (c, a);
            3
        }
        _ => return None,
    };
    Some((out, n))
}

/// Inferencia y propagación sobre un grafo y su problema. Lleva la memoria de trabajo de la
/// transitividad y la cifra `reduced_trans` acumulada.
pub struct Propagator<'a> {
    g: &'a OverlayGraph,
    p: &'a LayerProblem,
    scratch: TransitivityScratch,
    third: Vec<u32>,
    trans: TransitivityCount,
}

impl<'a> Propagator<'a> {
    pub fn new(g: &'a OverlayGraph, p: &'a LayerProblem) -> Self {
        Propagator {
            g,
            p,
            scratch: TransitivityScratch::new(g.faces_cells.len(), g.cells_points.len()),
            third: Vec::new(),
            trans: TransitivityCount { all: 0, reduced: 0 },
        }
    }

    /// Las cifras de transitividad acumuladas por `initial_assignment` y `get_components`
    /// (antes de dividir entre 3: `triples()` / `reduced_triples()` son las del CSV).
    pub fn trans(&self) -> TransitivityCount {
        self.trans
    }

    fn var_of(&self, x: u32, y: u32) -> Result<usize, SolverError> {
        variable_index(&self.p.bf, x as usize, y as usize)
            .ok_or(SolverError::MissingVariable { a: x, b: y })
    }

    /// `unpack_cons`: las restricciones de tipo `ty` de la variable `var`, como caras
    /// rellenadas con ceros hasta 4. `count` acumula la cifra de transitividad.
    fn constraint_list(
        &mut self,
        ty: ConstraintType,
        var: usize,
        count: bool,
        out: &mut Vec<[u32; 4]>,
    ) {
        out.clear();
        if ty == ConstraintType::Transitivity {
            let Some(&key) = self.p.bf.get(var) else { return };
            let (a, b) = unpair_key(key);
            let all = self.scratch.third_faces(
                &self.g.faces_cells,
                &self.g.cells_faces,
                Some(&self.p.cc),
                a as usize,
                b as usize,
                &mut self.third,
            );
            if count {
                self.trans.all += all as u64;
                self.trans.reduced += self.third.len() as u64;
            }
            out.extend(self.third.iter().map(|&c| [a, b, c, 0]));
        } else {
            for &k in self.p.constraints.of_variable(ty, var) {
                let f = self.p.constraints.faces(ty, k as usize);
                let mut row = [0u32; 4];
                for (slot, &x) in row.iter_mut().zip(f) {
                    *slot = x;
                }
                out.push(row);
            }
        }
    }

    /// `infer`: qué se deduce de la restricción `ty` sobre las caras `faces` con la asignación
    /// `ba`. Si hay variables forzadas, quedan en `forced` como `(variable, valor)`.
    pub fn infer(
        &self,
        ty: ConstraintType,
        faces: &[u32],
        ba: &[u8],
        forced: &mut Vec<(usize, u8)>,
    ) -> Result<Inference, SolverError> {
        forced.clear();
        let (pairs, n) = pairs_of(ty, faces).ok_or(SolverError::BadInput)?;
        let tab = table(ty);
        let (mut code, mut weight) = (0usize, 1usize);
        for &(x, y) in &pairs[..n] {
            let var = self.var_of(x, y)?;
            let a = *ba.get(var).ok_or(SolverError::BadInput)?;
            let d = if y < x { flip(a) } else { a };
            code += d as usize * weight;
            weight *= 3;
        }
        Ok(match tab.implied(code) {
            Implied::Conflict => Inference::Conflict,
            Implied::Alive => Inference::Alive,
            Implied::Dead => Inference::Dead,
            Implied::Forced(list) => {
                for &(j, a) in list {
                    let &(x, y) = pairs[..n].get(j as usize).ok_or(SolverError::BadInput)?;
                    let var = self.var_of(x, y)?;
                    forced.push((var, if y < x { flip(a) } else { a }));
                }
                Inference::Forced
            }
        })
    }

    /// `propagate`: asigna `a` a la variable `var` y cierra por anchura lo que se deduce.
    /// Devuelve las variables asignadas (la primera es `var`); si algo choca, las variables de
    /// esta llamada vuelven a 0 y devuelve un vector vacío.
    pub fn propagate(
        &mut self,
        var: usize,
        a: u8,
        ba: &mut [u8],
    ) -> Result<Vec<usize>, SolverError> {
        if ba.len() != self.p.bf.len() || var >= ba.len() {
            return Err(SolverError::BadInput);
        }
        let mut assigned = vec![var];
        ba[var] = a;
        let mut list: Vec<[u32; 4]> = Vec::new();
        let mut forced: Vec<(usize, u8)> = Vec::new();
        let mut idx = 0;
        while idx < assigned.len() {
            let i = assigned[idx];
            for ty in CONSTRAINT_TYPES {
                self.constraint_list(ty, i, false, &mut list);
                let n = face_count(ty);
                for f in &list {
                    match self.infer(ty, &f[..n], ba, &mut forced)? {
                        Inference::Conflict => {
                            for &j in &assigned {
                                ba[j] = 0;
                            }
                            return Ok(Vec::new());
                        }
                        Inference::Forced => {
                            for &(j, s) in &forced {
                                if ba[j] == 0 {
                                    assigned.push(j);
                                    ba[j] = s;
                                } else if ba[j] != s {
                                    for &k in &assigned {
                                        ba[k] = 0;
                                    }
                                    return Ok(Vec::new());
                                }
                            }
                        }
                        Inference::Alive | Inference::Dead => {}
                    }
                }
            }
            idx += 1;
        }
        Ok(assigned)
    }

    /// `error_faces`: las caras implicadas en el conflicto de la restricción `ty` sobre
    /// `faces`: las de las variables de la restricción y, siguiendo la traza `bp`, las de
    /// todas las que llevaron a asignarlas. Ordenadas y sin repetir.
    pub fn error_faces(
        &mut self,
        ty: ConstraintType,
        faces: &[u32],
        ba: &[u8],
        bp: &[Parent],
    ) -> Result<Vec<u32>, SolverError> {
        let (pairs, n) = pairs_of(ty, faces).ok_or(SolverError::BadInput)?;
        let mut vars = Vec::new();
        for &(x, y) in &pairs[..n] {
            vars.push(self.var_of(x, y)?);
        }
        let mut seen: BTreeSet<usize> = BTreeSet::new();
        let mut list: Vec<[u32; 4]> = Vec::new();
        while let Some(i) = vars.pop() {
            seen.insert(i);
            if ba.get(i).copied().unwrap_or(0) == 0 {
                continue;
            }
            if let Some(&Parent::From { ty: pty, var, ci }) = bp.get(i) {
                self.constraint_list(pty, var, false, &mut list);
                let Some(row) = list.get(ci) else { continue };
                let (pp, pn) =
                    pairs_of(pty, &row[..face_count(pty)]).ok_or(SolverError::BadInput)?;
                for &(x, y) in &pp[..pn] {
                    let j = self.var_of(x, y)?;
                    if !seen.contains(&j) {
                        vars.push(j);
                    }
                }
            }
        }
        let mut out: BTreeSet<u32> = BTreeSet::new();
        for i in seen {
            let &key = self.p.bf.get(i).ok_or(SolverError::BadInput)?;
            let (a, b) = unpair_key(key);
            out.insert(a);
            out.insert(b);
        }
        Ok(out.into_iter().collect())
    }

    /// `get_components`: la componente 0 es lo ya asignado (en orden creciente) y las demás
    /// los grupos de variables sin asignar conectados por restricciones no muertas, de menor a
    /// mayor tamaño (a igual tamaño, por orden de descubrimiento).
    pub fn get_components(&mut self, ba: &[u8]) -> Result<Vec<Vec<usize>>, SolverError> {
        if ba.len() != self.p.bf.len() {
            return Err(SolverError::BadInput);
        }
        let assigned: Vec<usize> = (0..ba.len()).filter(|&i| ba[i] != 0).collect();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut seen = vec![false; ba.len()];
        let mut list: Vec<[u32; 4]> = Vec::new();
        let mut forced: Vec<(usize, u8)> = Vec::new();
        for start in 0..ba.len() {
            if seen[start] || ba[start] != 0 {
                continue;
            }
            let mut stack = vec![start];
            seen[start] = true;
            let mut si = 0;
            while si < stack.len() {
                let bi = stack[si];
                for ty in CONSTRAINT_TYPES {
                    self.constraint_list(ty, bi, true, &mut list);
                    let n = face_count(ty);
                    for f in &list {
                        if self.infer(ty, &f[..n], ba, &mut forced)? == Inference::Dead {
                            continue;
                        }
                        let (pairs, pn) = pairs_of(ty, &f[..n]).ok_or(SolverError::BadInput)?;
                        for &(x, y) in &pairs[..pn] {
                            let j = self.var_of(x, y)?;
                            if !seen[j] && ba[j] == 0 {
                                stack.push(j);
                                seen[j] = true;
                            }
                        }
                    }
                }
                si += 1;
            }
            groups.push(stack);
        }
        groups.sort_by_key(|c| c.len()); // estable
        groups.insert(0, assigned);
        Ok(groups)
    }
}

/// Estado de [`InitialAssignment::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitialStatus {
    Running,
    Done,
}

/// `initial_assignment` como máquina de estados: cierra las semillas por niveles (anchura).
#[derive(Debug, Clone)]
pub struct InitialAssignment {
    ba: Vec<u8>,
    bp: Vec<Parent>,
    level: Vec<(usize, u8)>,
    next_level: Vec<(usize, u8)>,
    /// Valor pendiente de cada variable en `next_level` (0 = ninguno).
    pending: Vec<u8>,
    pos: usize,
    applied: bool,
    depth: u32,
    done: bool,
    error: Option<PrepareError>,
}

impl InitialAssignment {
    pub fn new(ba0: Vec<u8>) -> InitialAssignment {
        let n = ba0.len();
        let mut bp = vec![Parent::Unset; n];
        let mut level = Vec::new();
        for (i, &a) in ba0.iter().enumerate() {
            if a != 0 {
                level.push((i, a));
                bp[i] = Parent::Root;
            }
        }
        InitialAssignment {
            ba: ba0,
            bp,
            level,
            next_level: Vec::new(),
            pending: vec![0; n],
            pos: 0,
            applied: false,
            depth: 0,
            done: false,
            error: None,
        }
    }

    /// La asignación actual (completa cuando `step` devolvió `Done`).
    pub fn assignment(&self) -> &[u8] {
        &self.ba
    }

    /// Niveles de anchura cerrados hasta ahora.
    pub fn depth(&self) -> u32 {
        self.depth
    }

    /// La asignación terminada.
    pub fn into_assignment(self) -> Vec<u8> {
        self.ba
    }

    /// Procesa hasta `max_units` variables (mínimo 1). Tras un error, devuelve siempre el mismo.
    pub fn step(
        &mut self,
        pr: &mut Propagator<'_>,
        max_units: u64,
    ) -> Result<InitialStatus, PrepareError> {
        if let Some(e) = &self.error {
            return Err(e.clone());
        }
        if self.done {
            return Ok(InitialStatus::Done);
        }
        if self.ba.len() != pr.p.bf.len() {
            let e = PrepareError::Solver(SolverError::BadInput);
            self.error = Some(e.clone());
            return Err(e);
        }
        let max_units = max_units.max(1);
        let mut units = 0u64;
        let mut list: Vec<[u32; 4]> = Vec::new();
        let mut forced: Vec<(usize, u8)> = Vec::new();
        loop {
            if self.level.is_empty() {
                self.done = true;
                return Ok(InitialStatus::Done);
            }
            if !self.applied {
                for &(i, a) in &self.level {
                    self.ba[i] = a;
                }
                self.applied = true;
                self.pos = 0;
            }
            while self.pos < self.level.len() {
                if units >= max_units {
                    return Ok(InitialStatus::Running);
                }
                units += 1;
                let (i, _) = self.level[self.pos];
                self.pos += 1;
                if let Err(e) = self.process(pr, i, &mut list, &mut forced) {
                    self.error = Some(e.clone());
                    return Err(e);
                }
            }
            // Fin del nivel: las inferidas pasan a ser el nivel siguiente.
            for &(i, _) in &self.next_level {
                self.pending[i] = 0;
            }
            std::mem::swap(&mut self.level, &mut self.next_level);
            self.next_level.clear();
            self.applied = false;
            self.depth += 1;
        }
    }

    fn process(
        &mut self,
        pr: &mut Propagator<'_>,
        i: usize,
        list: &mut Vec<[u32; 4]>,
        forced: &mut Vec<(usize, u8)>,
    ) -> Result<(), PrepareError> {
        for ty in CONSTRAINT_TYPES {
            pr.constraint_list(ty, i, true, list);
            let n = face_count(ty);
            for (ci, f) in list.iter().enumerate() {
                match pr.infer(ty, &f[..n], &self.ba, forced)? {
                    Inference::Conflict => return Err(self.unsatisfiable(pr, ty, &f[..n])?),
                    Inference::Alive | Inference::Dead => {}
                    Inference::Forced => {
                        for &(j, a) in forced.iter() {
                            match self.pending[j] {
                                0 => {
                                    self.bp[j] = Parent::From { ty, var: i, ci };
                                    self.pending[j] = a;
                                    self.next_level.push((j, a));
                                }
                                other if other != a => {
                                    return Err(self.unsatisfiable(pr, ty, &f[..n])?);
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn unsatisfiable(
        &self,
        pr: &mut Propagator<'_>,
        ty: ConstraintType,
        faces: &[u32],
    ) -> Result<PrepareError, SolverError> {
        let conflict_faces = pr.error_faces(ty, faces, &self.ba, &self.bp)?;
        Ok(PrepareError::Unsatisfiable(Unsatisfiable {
            constraint: ty,
            faces: faces.to_vec(),
            conflict_faces,
        }))
    }
}

/// Lo que queda tras la asignación inicial y la partición en componentes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    /// Asignación tras el cierre de las semillas.
    pub assignment: Vec<u8>,
    /// Componente 0 = variables asignadas; el resto, grupos independientes por adivinar.
    pub components: Vec<Vec<usize>>,
    /// Cifras de transitividad (`reduced_trans` incluida) como las cuenta Flat-Folder.
    pub trans: TransitivityCount,
}

/// `initial_assignment` + `get_components` de una vez.
pub fn prepare(
    g: &OverlayGraph,
    problem: &LayerProblem,
    ba0: Vec<u8>,
) -> Result<Prepared, PrepareError> {
    let mut pr = Propagator::new(g, problem);
    let mut ia = InitialAssignment::new(ba0);
    ia.step(&mut pr, u64::MAX)?;
    let components = pr.get_components(ia.assignment())?;
    let trans = pr.trans();
    Ok(Prepared { assignment: ia.into_assignment(), components, trans })
}
