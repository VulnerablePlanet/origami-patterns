//! Backend WEB de la figura final: el Web Worker de `figure-worker` (cambio
//! `estado-plano-con-capas`, F3-C1, tarea C.3).
//!
//! La ventana nunca ejecuta el cálculo: manda la petición codificada (`figure-protocol`, bytes
//! con los `f64` como bits) a un worker y recibe `WorkerMsg` codificados. El cargador, las reglas
//! medidas del worker (arranque perezoso, `Ready`, `terminate()`) y su ranura viven en
//! [`crate::worker_slot`]: este módulo es la ranura [`Slot::Figure`]. El «Construir 3D» usa la
//! otra ([`Slot::Build`]) para que cancelar uno no mate al otro.
//!
//! NO verificado en navegador desde este módulo (ningún test lo ve): solo compila en wasm32.

use std::sync::mpsc::Sender;

use figure_protocol::{encode, TrackRequest, WorkerMsg};

use crate::worker_slot::{self, Slot};

/// Marca de «hay un cálculo en vuelo» (el worker de la figura es único y global).
pub struct Handle;

/// Manda la petición al worker (levantándolo si hace falta).
pub fn start(req: TrackRequest, sender: Sender<WorkerMsg>) -> Handle {
    let job = req.figure.job;
    worker_slot::start(Slot::Figure, job, encode(&req), sender);
    Handle
}

/// Cancelar = terminar el worker (el siguiente pedido levanta otro: 20-50 ms medidos).
pub fn cancel(_handle: Handle) {
    worker_slot::cancel(Slot::Figure);
}
