//! Ejecutor mínimo de futuros YA LISTOS: el que comparten el hilo trabajador de
//! escritorio y los tests.
//!
//! Los adaptadores síncronos (`MemVfs`, `StdVfs`) devuelven futuros que se
//! resuelven en el primer `poll`. Este `block_on` los sondea UNA vez con un
//! `Waker` nulo: si un futuro dijera `Pending` (un adaptador asíncrono real
//! pasado por error a un ejecutor síncrono), devuelve un error tipado en vez de
//! colgarse o hacer `panic`.

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

/// El futuro no estaba listo al primer sondeo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingFuture;

impl std::fmt::Display for PendingFuture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "futuro pendiente: este ejecutor solo admite operaciones inmediatas")
    }
}

impl std::error::Error for PendingFuture {}

pub fn block_on<F: Future>(future: F) -> Result<F::Output, PendingFuture> {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    match future.as_mut().poll(&mut cx) {
        Poll::Ready(v) => Ok(v),
        Poll::Pending => Err(PendingFuture),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resuelve_un_futuro_listo() {
        assert_eq!(block_on(async { 40 + 2 }), Ok(42));
        assert_eq!(block_on(std::future::ready("hola")), Ok("hola"));
    }

    #[test]
    fn encadena_awaits_de_futuros_listos() {
        async fn doble(x: u32) -> u32 {
            x * 2
        }
        assert_eq!(block_on(async { doble(doble(3).await).await }), Ok(12));
    }

    #[test]
    fn un_futuro_pendiente_devuelve_error_no_panic() {
        assert_eq!(block_on(std::future::pending::<()>()), Err(PendingFuture));
        assert!(PendingFuture.to_string().contains("pendiente"));
    }
}
