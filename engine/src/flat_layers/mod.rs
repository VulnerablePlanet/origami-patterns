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
//!
//! Este módulo es ADITIVO: `layer_order`, `LayerCertificate` y `box_pleating` no se tocan.

pub mod constraints;
pub mod math;
pub mod overlay;
pub mod solver;
pub mod state;
pub mod sweep_status;
pub mod variables;
