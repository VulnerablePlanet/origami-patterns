//! Bloqueo de edición por proyecto: UN escritor a la vez (PS-LOCK-1).
//!
//! Es un puerto aparte del `Vfs` porque el bloqueo NO es un archivo más: en
//! escritorio lo da el sistema operativo (`File::try_lock`, que se libera solo
//! si el proceso muere) y en el navegador, Web Locks. Aquí viven el trait y el
//! adaptador en memoria para tests; `FileLocks` está en `file_locks`.
//!
//! Quien NO tiene el bloqueo no queda vetado: abre en solo lectura o «abre
//! igualmente» con concurrencia optimista (huella → `Conflict`). Por eso
//! `list`, `export` y `save` nunca toman el bloqueo; solo lo MIRAN para la
//! insignia «Abierto en otra ventana».

use crate::error::StoreError;
use crate::id::ProjectId;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[allow(async_fn_in_trait)]
pub trait Locks {
    /// Toma el bloqueo de edición del proyecto. Si ya lo tiene esta misma
    /// instancia, es idempotente. Ocupado por otra ⇒ `Locked { holder }`.
    async fn acquire(&self, id: ProjectId) -> Result<(), StoreError>;

    /// Suelta el bloqueo propio (si no lo tenía, no hace nada).
    async fn release(&self, id: ProjectId);

    /// ¿Lo tiene OTRA instancia? Solo mira: no deja el bloqueo tomado.
    async fn is_locked_elsewhere(&self, id: ProjectId) -> bool;
}

/// Bloqueos en memoria. Varias instancias (`peer`) comparten la misma tabla
/// para simular dos ventanas o dos procesos.
#[derive(Debug, Clone)]
pub struct MemLocks {
    instance: String,
    held: Rc<RefCell<HashMap<ProjectId, String>>>,
}

impl MemLocks {
    pub fn new(instance: &str) -> Self {
        MemLocks { instance: instance.to_string(), held: Rc::default() }
    }

    /// Otra «ventana» sobre la MISMA tabla de bloqueos.
    pub fn peer(&self, instance: &str) -> Self {
        MemLocks { instance: instance.to_string(), held: self.held.clone() }
    }
}

impl Locks for MemLocks {
    async fn acquire(&self, id: ProjectId) -> Result<(), StoreError> {
        let mut held = self.held.borrow_mut();
        match held.get(&id) {
            Some(holder) if *holder != self.instance => {
                Err(StoreError::Locked { holder: holder.clone() })
            }
            _ => {
                held.insert(id, self.instance.clone());
                Ok(())
            }
        }
    }

    async fn release(&self, id: ProjectId) {
        let mut held = self.held.borrow_mut();
        if held.get(&id) == Some(&self.instance) {
            held.remove(&id);
        }
    }

    async fn is_locked_elsewhere(&self, id: ProjectId) -> bool {
        self.held.borrow().get(&id).is_some_and(|holder| *holder != self.instance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_on::block_on;
    use crate::id::{IdSource, RandomIdsForTests};

    fn run<T>(f: impl std::future::Future<Output = T>) -> T {
        block_on(f).expect("MemLocks resuelve al instante")
    }

    fn ids() -> (ProjectId, ProjectId) {
        let s = RandomIdsForTests::new(3);
        (s.new_id(), s.new_id())
    }

    #[test]
    fn adquirir_y_soltar() {
        let (a, _) = ids();
        let l = MemLocks::new("ventana A");
        run(l.acquire(a)).unwrap();
        run(l.acquire(a)).unwrap(); // idempotente para el mismo titular
        run(l.release(a));
        run(l.release(a)); // soltar de más no hace nada
        let b = l.peer("ventana B");
        run(b.acquire(a)).unwrap();
    }

    #[test]
    fn ocupado_da_locked_con_el_titular() {
        let (a, otro) = ids();
        let l1 = MemLocks::new("ventana A");
        let l2 = l1.peer("ventana B");
        run(l1.acquire(a)).unwrap();
        assert_eq!(run(l2.acquire(a)), Err(StoreError::Locked { holder: "ventana A".to_string() }));
        // Otro proyecto no está afectado.
        run(l2.acquire(otro)).unwrap();
    }

    #[test]
    fn soltar_libera_para_el_otro() {
        let (a, _) = ids();
        let l1 = MemLocks::new("A");
        let l2 = l1.peer("B");
        run(l1.acquire(a)).unwrap();
        assert!(run(l2.acquire(a)).is_err());
        run(l1.release(a));
        run(l2.acquire(a)).unwrap();
    }

    #[test]
    fn soltar_lo_que_no_es_tuyo_no_lo_libera() {
        let (a, _) = ids();
        let l1 = MemLocks::new("A");
        let l2 = l1.peer("B");
        run(l1.acquire(a)).unwrap();
        run(l2.release(a));
        assert!(run(l2.acquire(a)).is_err(), "A sigue siendo el titular");
    }

    #[test]
    fn la_insignia_solo_mira_los_bloqueos_ajenos_y_no_toma_nada() {
        let (a, _) = ids();
        let l1 = MemLocks::new("A");
        let l2 = l1.peer("B");
        assert!(!run(l2.is_locked_elsewhere(a)));
        run(l1.acquire(a)).unwrap();
        assert!(run(l2.is_locked_elsewhere(a)));
        assert!(!run(l1.is_locked_elsewhere(a)), "el propio no cuenta como «otra ventana»");
        // Mirar no tomó nada: al soltar A, B puede adquirir.
        run(l1.release(a));
        assert!(!run(l2.is_locked_elsewhere(a)));
        run(l2.acquire(a)).unwrap();
    }
}
