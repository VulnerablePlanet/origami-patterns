//! Ensamblado del Hessiano global por BLOQUES 3×3 (un bloque por par de nodos
//! que comparten un elemento). Los términos de energía (`energy.rs`) no saben
//! si escriben en una matriz densa o en el CSC disperso del solver: solo llaman
//! a [`HessianAssembler::add_block`].

use nalgebra::{DMatrix, Matrix3};
use std::collections::BTreeSet;

/// Recoge qué bloques `(a, b)` con `a >= b` son no nulos. Es la fase SIMBÓLICA:
/// el patrón de un recorrido es fijo (la malla no cambia), así que se construye
/// UNA vez y los valores se rellenan en cada iteración de Newton.
#[derive(Debug, Clone, Default)]
pub struct PatternBuilder {
    blocks: BTreeSet<(usize, usize)>,
}

impl PatternBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Declara el bloque entre los nodos `a` y `b` (en cualquier orden): se
    /// guarda el del triángulo inferior, `(max, min)`.
    pub fn add_block(&mut self, a: usize, b: usize) {
        self.blocks.insert((a.max(b), a.min(b)));
    }
}

/// Destino de los bloques 3×3 de un Hessiano simétrico.
///
/// Convención de [`add_block`](Self::add_block): cada par de nodos DISTINTOS se
/// emite UNA sola vez; el destino completa la simetría (`(b, a) = mᵀ`).
#[derive(Debug)]
pub struct HessianAssembler<'a> {
    sink: Sink<'a>,
}

#[derive(Debug)]
enum Sink<'a> {
    /// Matriz densa completa `3n × 3n` (referencia de los tests).
    Dense(DMatrix<f64>),
    #[allow(dead_code)]
    Phantom(std::marker::PhantomData<&'a ()>),
}

impl<'a> HessianAssembler<'a> {
    /// Ensamblador denso de `n_nodes` nodos, a cero.
    pub fn dense(n_nodes: usize) -> Self {
        Self { sink: Sink::Dense(DMatrix::zeros(3 * n_nodes, 3 * n_nodes)) }
    }

    /// Suma el bloque `m` (filas del nodo `a`, columnas del nodo `b`).
    pub fn add_block(&mut self, a: usize, b: usize, m: &Matrix3<f64>) {
        match &mut self.sink {
            Sink::Dense(d) => {
                let mut v = d.fixed_view_mut::<3, 3>(3 * a, 3 * b);
                v += m;
                if a != b {
                    let mut t = d.fixed_view_mut::<3, 3>(3 * b, 3 * a);
                    t += m.transpose();
                }
            }
            Sink::Phantom(_) => unreachable!(),
        }
    }

    /// La matriz densa ensamblada (solo para el ensamblador denso).
    pub fn into_dense(self) -> DMatrix<f64> {
        match self.sink {
            Sink::Dense(d) => d,
            Sink::Phantom(_) => unreachable!(),
        }
    }
}
