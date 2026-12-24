//! El mostrador entre el servidor y la ventana.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::time::Duration;

use agent_tools::tree::PictureFrame;
use agent_tools::{ErrorCode, ToolError};
use editor_core::document::EditorDocument;
use serde::Serialize;
use tokio::sync::oneshot;

/// Peticiones en espera como mucho: si la ventana no da abasto se dice, no se acumula.
pub const QUEUE: usize = 64;

/// Lo que la ventana sabe hacer. Una sola primitiva de escritura ([`Request::Commit`]): todo lo
/// demás se calcula antes, sobre una copia.
#[derive(Debug)]
pub enum Request {
    Read,
    Commit(Box<Commit>),
    /// Deshacer o rehacer, solo si el documento abierto es `base`.
    Undo {
        base: Box<EditorDocument>,
    },
    Redo {
        base: Box<EditorDocument>,
    },
    /// Lanza «Simular en 3D» sobre `base`. No espera al resultado.
    Simulate {
        base: Box<EditorDocument>,
    },
}

/// Sustituir el documento `base` por `next`, como UNA entrada de deshacer. Si el abierto ya no
/// es `base`, la ventana responde conflicto y no cambia nada.
#[derive(Debug)]
pub struct Commit {
    pub base: EditorDocument,
    pub next: EditorDocument,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub document: EditorDocument,
    pub session: Session,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Session {
    pub project: String,
    pub read_only: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub view: View,
    pub simulation: BuildState,
    /// La imagen de referencia de la pestaña Árbol, si hay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree_picture: Option<PictureFrame>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum View {
    #[serde(rename = "2d")]
    Flat,
    #[serde(rename = "3d")]
    Folded,
}

/// En qué quedó el último «Simular en 3D».
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", content = "message", rename_all = "snake_case")]
pub enum BuildState {
    Idle,
    Computing,
    Built,
    /// Salió adelante, con una salvedad.
    Warning(String),
    Rejected(String),
    NeedsAssignment,
}

const PENDING: u8 = 0;
const CLAIMED: u8 = 1;
const ABANDONED: u8 = 2;

/// Una petición en la cola. La ventana la atiende con [`Job::answer`].
#[derive(Debug)]
pub struct Job {
    request: Request,
    state: Arc<AtomicU8>,
    reply: oneshot::Sender<Result<Snapshot, ToolError>>,
}

impl Job {
    /// La atiende, salvo que quien la pidió ya se haya ido. Así una orden que caducó NO se aplica
    /// tarde, cuando el agente ya la dio por fallida y quizá la repitió.
    pub fn answer(self, serve: impl FnOnce(Request) -> Result<Snapshot, ToolError>) {
        if take(&self.state, CLAIMED) {
            // Si el agente se fue justo ahora, el resultado no tiene a quién ir: no es un error.
            let _ = self.reply.send(serve(self.request));
        }
    }
}

fn take(state: &AtomicU8, to: u8) -> bool {
    state.compare_exchange(PENDING, to, Ordering::AcqRel, Ordering::Acquire).is_ok()
}

/// El lado de la ventana.
#[derive(Debug)]
pub struct Jobs(Receiver<Job>);

impl Jobs {
    /// La siguiente petición, sin esperar.
    pub fn next(&self) -> Option<Job> {
        self.0.try_recv().ok()
    }
}

/// El lado del servidor.
pub(crate) struct Bridge {
    queue: SyncSender<Job>,
    wake: Box<dyn Fn() + Send + Sync>,
    timeout: Duration,
}

impl Bridge {
    pub(crate) fn new(wake: Box<dyn Fn() + Send + Sync>, timeout: Duration) -> (Self, Jobs) {
        let (queue, jobs) = std::sync::mpsc::sync_channel(QUEUE);
        (Bridge { queue, wake, timeout }, Jobs(jobs))
    }

    pub(crate) async fn ask(&self, request: Request) -> Result<Snapshot, ToolError> {
        let (reply, mut answer) = oneshot::channel();
        // Si esta petición se cancela (el cliente cierra la conexión), también se abandona.
        let guard = Abandon(Arc::new(AtomicU8::new(PENDING)));
        let job = Job { request, state: guard.0.clone(), reply };
        self.queue.try_send(job).map_err(|e| match e {
            TrySendError::Full(_) => {
                ToolError::new(ErrorCode::Busy, "el editor tiene demasiadas peticiones en espera")
            }
            TrySendError::Disconnected(_) => closed(),
        })?;
        (self.wake)();
        let answered =
            match tokio::time::timeout(self.timeout, &mut answer).await {
                Ok(answered) => answered,
                Err(_) if take(&guard.0, ABANDONED) => return Err(ToolError::new(
                    ErrorCode::Timeout,
                    "el editor no respondió a tiempo (¿un gesto a medias o un diálogo abierto?). \
                     No se aplicó nada.",
                )),
                // La ventana la cogió justo al vencer el plazo: ya la está aplicando, se espera.
                Err(_) => answer.await,
            };
        answered.unwrap_or_else(|_| Err(closed()))
    }
}

struct Abandon(Arc<AtomicU8>);

impl Drop for Abandon {
    fn drop(&mut self) {
        take(&self.0, ABANDONED);
    }
}

fn closed() -> ToolError {
    ToolError::new(ErrorCode::Internal, "el editor se está cerrando")
}
