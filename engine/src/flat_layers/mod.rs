// Port a Rust de Flat-Folder (https://github.com/origamimagiro/flat-folder), commit
// d50004815fb738d009e5b87b2307fbaefa717ef0. Origen: compute.js, batch.js (process_file)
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

//! Capas del estado plano plegado (port de Flat-Folder). Esqueleto del lote F1-A.
//!
//! Un port de Flat-Folder se lee mejor si se conservan sus nombres: `V` vértices, `EV`
//! aristas, `FV` caras, `P` puntos, `SP` segmentos y `CP` celdas del estado plano.
//!
//! # Desviaciones deliberadas respecto del original
//!
//! 1. `atan2` (la única trascendente de Flat-Folder, en `M.angle`) se sustituye por un
//!    pseudo-ángulo monótono, para que el módulo solo use `+ − × ÷ √` (invariante I7).
//! 2. Las claves de pares son enteros (`u32`, `u32`) ordenados NUMÉRICAMENTE; el original
//!    las ordena como cadenas (lexicográficamente). Cambia QUÉ primer estado sale, no los
//!    conteos.
//! 3. `**0.5` es `sqrt`.
//! 4. Nada itera un `HashMap`: todo orden es determinista (vectores ordenados, `BTreeMap`).
//! 5. El estado del barrido es un AVL fiel al original, NO la lista ordenada con búsqueda
//!    binaria que preveía el design: con un `eps` grueso el comparador no es un orden total
//!    coherente y el resultado depende de la forma del árbol (medido: 3 de 741 ejemplos de
//!    Flat-Folder daban otro `eps_i` con la lista ordenada; con el AVL, los 741 coinciden).
//! 6. Dos aristas colineales que separan el MISMO par de caras (un vértice recto de grado 2 a
//!    mitad de un pliegue, como en los patrones importados) no generan restricción entre sí.
//!    Flat-Folder las empareja y revienta con un `TypeError`; aquí son trozos de un pliegue.
//!    Por la misma razón, en `cells_faces` varias aristas de un segmento que separan las mismas
//!    caras cuentan una sola vez (Flat-Folder las suma y la diferencia simétrica de la travesía
//!    las cancela o duplica caras en las celdas).
//! 7. El overlay es REANUDABLE ([`OverlayBuilder`]): cada paso es un barrido del `eps`
//!    adaptativo, las celdas o las caras por celda, y el grafo es idéntico al de una pasada
//!    (741/741 ejemplos contra el JS). Flat-Folder lo hace de una vez; aquí un paso no pasa de
//!    ~12 ms en el patrón mayor medido (1428 caras).
//! 8. El `eps` adaptativo exige que la racha de barridos dé el MISMO grafo (no solo los mismos
//!    conteos de puntos y segmentos), que cada línea quede cubierta por sus segmentos y que el
//!    grafo sea plano (ningún punto en el interior de un segmento); si no,
//!    el barrido cuenta como uno que no cierra. Con el criterio original el resolvedor NO era
//!    invariante por giro en abanicos plegados (`Solved` falso o `MissingVariable` según el
//!    giro): ver la documentación de [`overlay`].
//! 9. `error_faces` sigue también la traza de las variables forzadas en el nivel en curso
//!    (pendientes: tienen padre en `bp` pero aún no están en `ba`). La propagación es por
//!    niveles y Flat-Folder escribe `BA` al momento; sin esto, cuando dos restricciones del
//!    mismo nivel forzaban valores opuestos, la explicación perdía una rama y las caras en
//!    conflicto no bastaban para reproducir el conflicto (tira 1,1,1,1,1,2 con el primer
//!    pliegue sin plegar y cuatro valles: faltaba la cara 1, la que lleva las taco-tortilla
//!    que existen por su borde sin plegar). Las caras en conflicto
//!    pueden ser MÁS que en el original; los nogoods del asignador por roles
//!    (`assignment::nogood`) dependen de que la explicación sea completa.
//! 10. Amplía la nº 8: un barrido tampoco cierra si en un segmento viajan líneas que NO son
//!     colineales (los extremos de la más corta a más de `2·eps` de la recta de la más larga)
//!     o si dos segmentos se CRUZAN por su interior sin un punto en el cruce. Medido en
//!     abanicos plegados todo valle (tarea 2.0b): tres `eps` seguidos daban el MISMO grafo con
//!     un segmento corto junto al vértice que llevaba pliegues a 10° entre sí (entre ellos las
//!     dos aristas de una misma cara: `TacoTaco [2,3,3,4]`, `MissingVariable`), o con un cruce
//!     a más de `eps` de cualquier punto que el barrido no había visto (`TacoTortilla
//!     [1,2,3]`). El criterio de Flat-Folder (solo conteos) elige ese mismo `eps`: el original
//!     tiene el mismo defecto. En 360 000 llamadas al azar (abanicos de 3 a 8 sectores, tres
//!     giros, dos papeles) se pasa de 5 `MissingVariable` de restricciones, 3 del solver y 1
//!     veredicto falso, a 0.
//!
//! Este módulo es ADITIVO: `layer_order`, `LayerCertificate` y `box_pleating` no se tocan.

pub mod constraints;
pub mod job;
pub mod math;
pub mod overlay;
pub mod solver;
pub mod state;
pub mod sweep_status;
pub mod variables;

use crate::cp::CreasePattern;
use crate::flat_diagnosis::FlatFrame;
use crate::flat_layers::math::Pt;
use crate::flat_layers::overlay::{
    cells_faces, edges_faces_to_ef_fe, points_segments_to_faces, OverlayError, PointsSegments,
    PointsSegmentsBuilder,
};

/// Entrada del port: el estado plano como listas planas, sin tipos del CP.
///
/// Es la frontera «inyectable» del design: el oráculo (Flat-Folder) y los tests pueden dar
/// posiciones propias; la producción las toma del [`FlatFrame`] de `flat_diagnosis`.
#[derive(Debug, Clone, PartialEq)]
pub struct FlatInput {
    /// Posición PLEGADA de cada vértice (`Vf`).
    pub positions: Vec<Pt>,
    /// Aristas como pares de vértices (`EV`). Las de borde y los labios de un corte
    /// cuentan igual: una arista con una sola cara es una arista de borde.
    pub edges: Vec<[usize; 2]>,
    /// Caras como listas de vértices (`FV`), orientadas antihorario y coherentes entre sí.
    pub faces: Vec<Vec<usize>>,
}

impl FlatInput {
    /// Toma las posiciones del [`FlatFrame`] y las aristas y caras del CP.
    pub fn from_cp(cp: &CreasePattern, frame: &FlatFrame) -> FlatInput {
        FlatInput {
            positions: frame.positions.iter().map(|p| [p.x, p.y]).collect(),
            edges: cp.creases.iter().map(|c| [c.v0, c.v1]).collect(),
            faces: cp.faces.iter().map(|f| f.vertices.clone()).collect(),
        }
    }
}

/// El grafo de solapamiento completo: lo que `compute.js` llama `FOLD` + `CELL`.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayGraph {
    /// Exponente del `eps` adaptativo (`eps = d/2^eps_i`).
    pub eps_i: u32,
    /// `P`: puntos distintos del estado plegado.
    pub points: Vec<Pt>,
    /// `SP`: segmentos como pares de puntos.
    pub segments_points: Vec<[usize; 2]>,
    /// `SE`: aristas de entrada que caen sobre cada segmento.
    pub segments_edges: Vec<Vec<usize>>,
    /// `CP`: celdas como listas de puntos.
    pub cells_points: Vec<Vec<usize>>,
    /// `SC`: celdas a cada lado de un segmento (una sola = segmento de borde).
    pub segments_cells: Vec<Vec<usize>>,
    /// `CS`: segmentos de cada celda.
    pub cells_segments: Vec<Vec<usize>>,
    /// `EF`: caras de cada arista de entrada.
    pub edges_faces: Vec<Vec<usize>>,
    /// `FE`: aristas de cada cara.
    pub faces_edges: Vec<Vec<usize>>,
    /// `CF`: caras que cubren cada celda (ordenadas).
    pub cells_faces: Vec<Vec<usize>>,
    /// `FC`: celdas que cubre cada cara.
    pub faces_cells: Vec<Vec<usize>>,
}

/// Cifras del grafo, las columnas del CSV del oráculo que no son del solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayStats {
    pub vertices: usize,
    pub edges: usize,
    pub faces: usize,
    pub points: usize,
    pub segments: usize,
    pub cells: usize,
    pub eps_i: u32,
}

impl OverlayGraph {
    /// `vertices`/`edges`/`faces` son los del CP de entrada.
    pub fn stats(&self, input: &FlatInput) -> OverlayStats {
        OverlayStats {
            vertices: input.positions.len(),
            edges: input.edges.len(),
            faces: input.faces.len(),
            points: self.points.len(),
            segments: self.segments_points.len(),
            cells: self.cells_points.len(),
            eps_i: self.eps_i,
        }
    }
}

/// `get_cell` de `compute.js`: puntos, segmentos y celdas del estado plano, y la relación
/// cara <-> celda. Nunca entra en pánico. Es [`OverlayBuilder`] llevado hasta el final.
pub fn build_overlay(input: &FlatInput) -> Result<OverlayGraph, OverlayError> {
    let mut b = OverlayBuilder::new(input)?;
    loop {
        if let Some(g) = b.step()? {
            return Ok(g);
        }
    }
}

/// Etapa de [`OverlayBuilder`].
#[derive(Debug, Clone)]
enum OverlayStage {
    /// Puntos y segmentos con el `eps` adaptativo (un barrido por paso).
    Points(PointsSegmentsBuilder),
    /// Celdas y relaciones arista <-> cara (barato).
    Cells(PointsSegments),
    /// Caras por celda: lo último.
    Faces(Box<CellsDone>),
    Done,
}

/// Lo que hay al terminar la etapa de celdas.
#[derive(Debug, Clone)]
struct CellsDone {
    ps: PointsSegments,
    cells: Vec<Vec<usize>>,
    segments_cells: Vec<Vec<usize>>,
    cells_segments: Vec<Vec<usize>>,
    edges_faces: Vec<Vec<usize>>,
    faces_edges: Vec<Vec<usize>>,
}

/// [`build_overlay`] TROCEADO y reanudable: cada [`step`](OverlayBuilder::step) es una unidad
/// de trabajo acotada (un barrido del `eps` adaptativo, las celdas, o las caras por celda) y el
/// grafo final es EXACTAMENTE el de `build_overlay` (que es este constructor llevado hasta el
/// final). Medido: el barrido es lo que domina el overlay y cuesta ~10 ms en un patrón de 1400
/// caras, frente a los ~40 ms del conjunto.
#[derive(Debug, Clone)]
pub struct OverlayBuilder {
    input: FlatInput,
    stage: OverlayStage,
}

impl OverlayBuilder {
    /// Falla de entrada con índices fuera de rango, sin líneas o con coordenadas no finitas.
    pub fn new(input: &FlatInput) -> Result<OverlayBuilder, OverlayError> {
        let n = input.positions.len();
        if input.edges.iter().any(|e| e[0] >= n || e[1] >= n)
            || input.faces.iter().any(|f| f.iter().any(|&v| v >= n))
        {
            return Err(OverlayError::BadIndex);
        }
        let lines: Vec<[Pt; 2]> =
            input.edges.iter().map(|e| [input.positions[e[0]], input.positions[e[1]]]).collect();
        Ok(OverlayBuilder {
            input: input.clone(),
            stage: OverlayStage::Points(PointsSegmentsBuilder::new(lines)?),
        })
    }

    /// Una unidad de trabajo. `Ok(None)` = sigue; `Ok(Some(grafo))` = terminó (más pasos dan
    /// [`OverlayError::Finished`]). Tras un error el constructor queda terminado.
    pub fn step(&mut self) -> Result<Option<OverlayGraph>, OverlayError> {
        match std::mem::replace(&mut self.stage, OverlayStage::Done) {
            OverlayStage::Done => Err(OverlayError::Finished),
            OverlayStage::Points(mut b) => {
                match b.step()? {
                    Some(ps) => self.stage = OverlayStage::Cells(ps),
                    None => self.stage = OverlayStage::Points(b),
                }
                Ok(None)
            }
            OverlayStage::Cells(ps) => {
                let (_, cells) = points_segments_to_faces(&ps.points, &ps.segments_points);
                let (segments_cells, cells_segments) =
                    edges_faces_to_ef_fe(&ps.segments_points, &cells)?;
                let (edges_faces, faces_edges) =
                    edges_faces_to_ef_fe(&self.input.edges, &self.input.faces)?;
                self.stage = OverlayStage::Faces(Box::new(CellsDone {
                    ps,
                    cells,
                    segments_cells,
                    cells_segments,
                    edges_faces,
                    faces_edges,
                }));
                Ok(None)
            }
            OverlayStage::Faces(d) => {
                let CellsDone {
                    ps,
                    cells,
                    segments_cells,
                    cells_segments,
                    edges_faces,
                    faces_edges,
                } = *d;
                let (cells_faces, faces_cells) = cells_faces(
                    &edges_faces,
                    self.input.faces.len(),
                    &ps.points,
                    &ps.segments_points,
                    &ps.segments_edges,
                    &cells,
                    &segments_cells,
                )?;
                Ok(Some(OverlayGraph {
                    eps_i: ps.eps_i,
                    points: ps.points,
                    segments_points: ps.segments_points,
                    segments_edges: ps.segments_edges,
                    cells_points: cells,
                    segments_cells,
                    cells_segments,
                    edges_faces,
                    faces_edges,
                    cells_faces,
                    faces_cells,
                }))
            }
        }
    }
}
