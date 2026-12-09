//! «Actualizar ahora»: de la pulsacion del boton a la despedida de la aplicacion (change
//! `actualizacion-automatica`, lote 4). Solo escritorio.
//!
//! Lo lento —descargar (hasta 128 MiB), verificar, escribir a disco, preguntar por otras ventanas
//! (hasta 15 s)— va en UN hilo por intento; la interfaz solo mira el resultado en cada fotograma.
//!
//! Lo que se garantiza aqui:
//!
//! - nada de esto empieza sin la peticion del usuario, y con un intento en marcha otra peticion no
//!   lanza un segundo;
//! - el paquete se verifica, y su version VERIFICADA se vuelve a comparar con la instalada, ANTES de
//!   escribirlo como instalable y de cerrar nada;
//! - cancelar vale en cualquier momento: un resultado que llega tarde no prepara ni cierra nada, y lo
//!   que hubiera escrito se borra con su plan (`UpdatePlan` es el dueno del archivo);
//! - en Windows no se sale si hay otras ventanas, NI si no se pudo comprobar: el instalador pasivo
//!   las cierra todas sin guardar;
//! - ningun fallo toca la version instalada.

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bevy::log::{debug, warn};
use minisign_verify::PublicKey;

use super::apply::recheck_staged;
use super::endpoints::{TransportRule, CONNECT_TIMEOUT, PACKAGE_BODY_TIMEOUT, PACKAGE_MAX_BYTES};
use super::feed::{PackageFormat, PlatformEntry};
use super::handoff::{Staged, UpdateHandoff, UpdatePlan};
use super::install_kind::InstallFacts;
use super::instances::Unverifiable;
use super::signature::{verify_into_package, SigError, VerifiedPackage};
use super::stage::{stage_appimage, stage_nsis, RealFs, StageError};
use super::transport::{fetch, FetchSpec, HttpFn, TransportError};
use super::version::{is_newer, Version};
use crate::project_session::{AfterLeave, Leaving, ProjectSessionRes};
use crate::toasts::ToastsRes;

/// Baja `url` entera, contando el progreso y parando si se levanta la cancelacion.
pub type DownloadFn = dyn Fn(&str, &mut dyn FnMut(u64, Option<u64>), &AtomicBool) -> Result<Vec<u8>, TransportError>
    + Send
    + Sync;

/// Cuantas OTRAS instancias de la aplicacion hay. `Err` no es «ninguna»: es «no se sabe».
pub type InstancesFn = dyn Fn() -> Result<usize, Unverifiable> + Send + Sync;

/// Lo que el trabajo necesita del sistema, inyectado.
pub struct InstallTools {
    pub download: Arc<DownloadFn>,
    pub other_instances: Arc<InstancesFn>,
    /// Donde se escribe el instalador NSIS (la temporal del sistema).
    pub temp_root: PathBuf,
    /// El archivo a sustituir si la instalacion es un AppImage.
    pub appimage: Option<PathBuf>,
}

/// Lo que depende de COMO esta instalada la aplicacion y de la maquina, y el relevo con `main`.
pub struct InstallSetup {
    /// Los hechos de la instalacion: de ellos salen el tipo y el archivo a sustituir.
    pub facts: InstallFacts,
    pub other_instances: Arc<InstancesFn>,
    pub temp_root: PathBuf,
    pub handoff: UpdateHandoff,
}

impl InstallSetup {
    /// El real: la temporal del sistema y la pregunta por otras ventanas de verdad.
    pub fn system(facts: InstallFacts, handoff: UpdateHandoff) -> Self {
        InstallSetup {
            facts,
            other_instances: Arc::new(system_other_instances),
            temp_root: std::env::temp_dir(),
            handoff,
        }
    }
}

#[cfg(windows)]
fn system_other_instances() -> Result<usize, Unverifiable> {
    super::instances::other_instances(std::process::id())
}

/// Fuera de Windows no se pregunta (solo hace falta con el instalador NSIS). Si alguna vez se
/// preguntara, lo honesto es «no se sabe».
#[cfg(not(windows))]
fn system_other_instances() -> Result<usize, Unverifiable> {
    Err(Unverifiable("solo se comprueba en Windows".to_string()))
}

/// Lo que se ofrecio en el aviso: todo lo que hace falta si el usuario dice que si.
#[derive(Debug, Clone)]
pub struct Offered {
    pub tag: String,
    /// El texto del aviso, para volver a ponerlo si el usuario cancela o sigue editando.
    pub text: String,
    /// Pagina de la version, ya validada con `is_allowed_notice_url`.
    pub page: Option<String>,
    /// La version que anuncia el manifiesto; la firma tiene que declarar la misma.
    pub version: Version,
    pub package: PlatformEntry,
}

/// Por que no se puede actualizar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallError {
    Download(TransportError),
    Signature(SigError),
    /// El paquete es autentico, pero no es mas nuevo que lo instalado.
    NotNewer,
    Stage(StageError),
    /// Hay otras ventanas de la aplicacion: el instalador las cerraria sin guardar.
    OtherInstances(usize),
    /// No se pudo saber si las hay: no es seguro seguir.
    InstancesUnknown(String),
    /// El hilo no arranco o murio sin contestar, o falta algo que deberia estar.
    Internal(String),
}

impl InstallError {
    /// Lo que lee el usuario. El detalle tecnico va al registro.
    pub fn text(&self) -> String {
        let why = match self {
            InstallError::Download(error) => match error {
                TransportError::Network(_) | TransportError::Io(_) => {
                    "No se pudo descargar la versión nueva: la conexión falló o se interrumpió."
                }
                TransportError::TimedOut => {
                    "No se pudo descargar la versión nueva: la descarga ha tardado demasiado."
                }
                TransportError::TooLarge => {
                    "No se pudo descargar la versión nueva: el paquete es más grande de lo esperado."
                }
                TransportError::InitialHostNotAllowed
                | TransportError::Hop(_)
                | TransportError::Cancelled => {
                    "No se pudo descargar la versión nueva: el servidor no la ha entregado."
                }
            },
            InstallError::Signature(_) => {
                "No se pudo actualizar: la firma del paquete descargado no es válida y no se ha usado."
            }
            InstallError::NotNewer => {
                "No se pudo actualizar: la versión descargada no es más nueva que la instalada."
            }
            InstallError::Stage(_) => {
                "No se pudo actualizar: no se ha podido guardar el paquete en el disco."
            }
            // Estos dos no son un fallo de la actualizacion: falta algo que puede hacer el usuario.
            InstallError::OtherInstances(_) => {
                return "Cierra las otras ventanas de Origami Patterns antes de actualizar: el \
                        instalador las cerraría sin guardar."
                    .to_string();
            }
            InstallError::InstancesUnknown(_) => {
                return "No se ha podido comprobar si hay otras ventanas abiertas, y el instalador \
                        las cerraría sin guardar. Ciérralas si las hay y vuelve a intentarlo."
                    .to_string();
            }
            InstallError::Internal(_) => "No se pudo actualizar: ha fallado algo inesperado.",
        };
        format!("{why} Tu versión instalada sigue intacta.")
    }
}

/// Por donde va el intento, para el aviso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Downloading {
        done: u64,
        total: Option<u64>,
    },
    /// Verificando, escribiendo y mirando si hay otras ventanas.
    Checking,
}

/// Como acabo el trabajo del hilo.
#[derive(Debug)]
pub enum Outcome {
    /// Preparado: se puede cerrar la aplicacion.
    Ready(UpdatePlan),
    /// Preparado, pero ahora no se puede salir. El plan se conserva: reintentar no vuelve a bajarlo.
    Blocked(UpdatePlan, InstallError),
    Failed(InstallError),
    /// El usuario lo cancelo: no queda nada.
    Cancelled,
}

/// Un trabajo: que bajar, con que se verifica y con que version se compara.
#[derive(Debug, Clone)]
pub struct InstallJob {
    pub offered: Offered,
    pub local: Version,
    /// Las claves EN USO (en una build de depuracion con las variables de prueba, solo esa).
    pub keys: Vec<PublicKey>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// La descarga real: el transporte propio sobre `http`, con el tope del paquete y SIN lista de hosts
/// (decide la firma). El tiempo total acota tambien a un servidor que acepta y no contesta.
pub fn package_downloader(http: Arc<HttpFn<'static>>, rule: TransportRule) -> Arc<DownloadFn> {
    Arc::new(move |url: &str, progress: &mut dyn FnMut(u64, Option<u64>), cancel: &AtomicBool| {
        let spec = FetchSpec {
            url,
            rule,
            limit: PACKAGE_MAX_BYTES,
            total_timeout: Some(CONNECT_TIMEOUT + PACKAGE_BODY_TIMEOUT),
            check_initial_host: false,
        };
        fetch(&spec, &*http, progress, cancel)
    })
}

/// Hace el trabajo entero y entrega el resultado con `deliver`. Corre en el hilo del intento.
pub fn run_job(
    job: &InstallJob,
    held: Option<UpdatePlan>,
    tools: &InstallTools,
    phase: &dyn Fn(Phase),
    cancel: &AtomicBool,
    disk: &Mutex<()>,
    deliver: &dyn Fn(Outcome),
) {
    let cancelled = || cancel.load(Ordering::SeqCst);
    // Lo que ya se bajo en un intento anterior, si sigue entero en el disco.
    let held = held.and_then(|plan| {
        phase(Phase::Checking);
        let _disk = lock(disk);
        match recheck_staged(&plan) {
            Ok(()) => Some(plan),
            Err(why) => {
                debug!("el paquete guardado ya no sirve, se vuelve a descargar: {why:?}");
                drop(plan); // borra su archivo, y tiene que ser con el candado tomado
                None
            }
        }
    });
    let package = match &held {
        Some(_) => None,
        None => match download_verified(job, tools, phase, cancel) {
            Ok(package) => Some(package),
            // Cancelar no es un fallo, falle como falle lo que estaba a medias.
            Err(_) if cancelled() => return deliver(Outcome::Cancelled),
            Err(why) => return deliver(Outcome::Failed(why)),
        },
    };
    phase(Phase::Checking);

    // Desde aqui y HASTA haber entregado el resultado, el disco es de este intento. Un plan que no
    // se entrega se suelta (y borra su archivo) ANTES de soltar el candado: el intento siguiente
    // usa el mismo nombre, y borrarselo despues le quitaria lo que acaba de escribir.
    let _disk = lock(disk);
    if cancelled() {
        drop(held);
        return deliver(Outcome::Cancelled);
    }
    let plan = match (held, package) {
        (Some(plan), _) => plan,
        (None, Some(package)) => match stage(job, tools, &package) {
            Ok(staged) => UpdatePlan::new(staged, job.keys.clone(), job.offered.page.clone()),
            Err(why) => return deliver(Outcome::Failed(why)),
        },
        (None, None) => {
            return deliver(Outcome::Failed(InstallError::Internal("sin paquete".into())))
        }
    };
    // El instalador de Windows cierra TODAS las ventanas de la aplicacion sin dejarlas guardar. En
    // Linux, sustituir el archivo no toca las que estan abiertas.
    let blocked = match plan.staged() {
        Staged::AppImage(_) => None,
        Staged::Nsis(_) => match (tools.other_instances)() {
            Ok(0) => None,
            Ok(n) => Some(InstallError::OtherInstances(n)),
            Err(Unverifiable(why)) => Some(InstallError::InstancesUnknown(why)),
        },
    };
    // Si se cancelo mientras tanto, ya nadie escucha: entregarlo lo suelta, y con el su archivo.
    deliver(match blocked {
        None => Outcome::Ready(plan),
        Some(why) => Outcome::Blocked(plan, why),
    });
}

/// Baja el paquete, exige su firma y que sea mas nuevo que lo instalado.
fn download_verified(
    job: &InstallJob,
    tools: &InstallTools,
    phase: &dyn Fn(Phase),
    cancel: &AtomicBool,
) -> Result<VerifiedPackage, InstallError> {
    let package = &job.offered.package;
    let mut progress = |done, total| phase(Phase::Downloading { done, total });
    let bytes =
        (tools.download)(&package.url, &mut progress, cancel).map_err(InstallError::Download)?;
    phase(Phase::Checking);
    let verified = verify_into_package(bytes, &package.signature, &job.keys, job.offered.version)
        .map_err(InstallError::Signature)?;
    // El manifiesto no esta firmado; la version del paquete si. Es ESA la que se compara: ni un
    // manifiesto manipulado ni un fallo al ofrecerlo pueden llevar a instalar algo mas viejo.
    if !is_newer(verified.version(), job.local) {
        return Err(InstallError::NotNewer);
    }
    Ok(verified)
}

/// Escribe el paquete verificado donde toca segun su formato.
fn stage(
    job: &InstallJob,
    tools: &InstallTools,
    package: &VerifiedPackage,
) -> Result<Staged, InstallError> {
    match job.offered.package.format {
        PackageFormat::Nsis => stage_nsis(package, &tools.temp_root, &RealFs)
            .map(Staged::Nsis)
            .map_err(InstallError::Stage),
        PackageFormat::AppImage => {
            let Some(target) = &tools.appimage else {
                return Err(InstallError::Internal("no hay AppImage que sustituir".to_string()));
            };
            stage_appimage(package, target, &job.keys, &RealFs)
                .map(Staged::AppImage)
                .map_err(InstallError::Stage)
        }
    }
}

/// Un intento en marcha.
struct Running {
    rx: Mutex<Receiver<Outcome>>,
    cancel: Arc<AtomicBool>,
    phase: Arc<Mutex<Phase>>,
    /// Lo ultimo que se enseno: el aviso solo se toca cuando cambia.
    shown: Phase,
}

impl Drop for Running {
    /// Soltar un intento ES cancelarlo. Primero se levanta la bandera y despues se suelta el canal:
    /// lo que ya hubiera en el (un plan listo) se suelta con el, y con el plan, su archivo.
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

enum Attempt {
    Idle,
    Running(Running),
    /// Preparado pero sin salir (habia otras ventanas, o el usuario siguio editando).
    Held(UpdatePlan),
    /// El plan esta en el relevo y la aplicacion se esta despidiendo.
    Leaving,
}

/// El estado de «Actualizar ahora».
pub struct Installer {
    tools: Arc<InstallTools>,
    handoff: UpdateHandoff,
    offer: Option<Offered>,
    attempt: Attempt,
    /// Un solo intento toca el disco a la vez: uno cancelado puede estar aun recogiendo lo suyo
    /// cuando empieza el siguiente, y los dos usarian los mismos nombres de archivo.
    disk: Arc<Mutex<()>>,
}

impl Installer {
    pub fn new(tools: InstallTools, handoff: UpdateHandoff) -> Self {
        Installer {
            tools: Arc::new(tools),
            handoff,
            offer: None,
            attempt: Attempt::Idle,
            disk: Arc::default(),
        }
    }

    /// El relevo con `main`.
    pub fn handoff(&self) -> &UpdateHandoff {
        &self.handoff
    }

    /// Hay un paquete que se puede instalar: se guarda para cuando el usuario lo pida.
    pub fn offer(&mut self, offered: Offered) {
        self.offer = Some(offered);
    }

    /// ¿Hay algo en marcha que mirar en cada fotograma?
    pub fn is_active(&self) -> bool {
        matches!(self.attempt, Attempt::Running(_) | Attempt::Leaving)
    }

    /// «Actualizar ahora» o «Reintentar».
    pub fn begin(&mut self, tag: &str, local: Version, keys: &[PublicKey], toasts: &mut ToastsRes) {
        let Some(offered) = self.offer.as_ref().filter(|o| o.tag == tag) else {
            debug!("se pidio instalar {tag}, que no es la version ofrecida: se ignora");
            return;
        };
        let held = match std::mem::replace(&mut self.attempt, Attempt::Idle) {
            // Ya hay uno en marcha, o ya se esta saliendo: el segundo clic no lanza nada.
            busy @ (Attempt::Running(_) | Attempt::Leaving) => {
                self.attempt = busy;
                return;
            }
            Attempt::Held(plan) => Some(plan).filter(|p| p.staged().version() == offered.version),
            Attempt::Idle => None,
        };
        let start = match &held {
            Some(_) => Phase::Checking,
            None => Phase::Downloading { done: 0, total: None },
        };
        let job = InstallJob { offered: offered.clone(), local, keys: keys.to_vec() };
        show_phase(toasts, tag, start);
        match spawn_job(job, held, &self.tools, &self.disk, start) {
            Ok(running) => self.attempt = Attempt::Running(running),
            Err(why) => self.fail(InstallError::Internal(why.to_string()), toasts),
        }
    }

    /// «Cancelar».
    pub fn cancel(&mut self, tag: &str, toasts: &mut ToastsRes) {
        let running = matches!(self.attempt, Attempt::Running(_));
        if running && self.offer.as_ref().is_some_and(|o| o.tag == tag) {
            // Soltar el intento levanta su bandera y tira lo que ya hubiera contestado.
            self.attempt = Attempt::Idle;
            self.show_offer(toasts);
        }
    }

    /// «No avisar de esta»: un paquete que esperaba preparado ya no hace falta.
    pub fn discard(&mut self) {
        if matches!(self.attempt, Attempt::Held(_)) {
            self.attempt = Attempt::Idle;
        }
    }

    /// Vuelve a poner el aviso con «Actualizar ahora».
    fn show_offer(&self, toasts: &mut ToastsRes) {
        if let Some(o) = &self.offer {
            toasts.show_update_offer(&o.tag, o.text.clone(), o.page.clone());
        }
    }

    /// Ensena el error. Solo se llega aqui despues de una accion del usuario.
    fn fail(&self, why: InstallError, toasts: &mut ToastsRes) {
        warn!("no se completo la actualizacion: {why:?}");
        if let Some(o) = &self.offer {
            toasts.show_update_error(&o.tag, why.text(), o.page.clone());
        }
    }

    /// Un fotograma. Devuelve `true` si hay que cerrar la aplicacion YA para actualizar (no hay ningun
    /// proyecto del que despedirse).
    #[must_use]
    pub fn step(
        &mut self,
        toasts: &mut ToastsRes,
        session: Option<&mut ProjectSessionRes>,
    ) -> bool {
        match &mut self.attempt {
            Attempt::Idle | Attempt::Held(_) => false,
            Attempt::Running(running) => {
                let received = lock(&running.rx).try_recv();
                let outcome = match received {
                    Err(TryRecvError::Empty) => {
                        let now = *lock(&running.phase);
                        if now != running.shown {
                            running.shown = now;
                            if let Some(o) = &self.offer {
                                show_phase(toasts, &o.tag, now);
                            }
                        }
                        return false;
                    }
                    Ok(outcome) => outcome,
                    Err(TryRecvError::Disconnected) => Outcome::Failed(InstallError::Internal(
                        "el hilo murio sin contestar".to_string(),
                    )),
                };
                self.attempt = Attempt::Idle;
                self.finish(outcome, toasts, session)
            }
            Attempt::Leaving => {
                let leaving = session.as_deref().and_then(ProjectSessionRes::leaving);
                if leaving.map(Leaving::then) == Some(AfterLeave::ExitForUpdate) {
                    return false;
                }
                // La despedida ya no esta: o termino (y el plan quedo comprometido, que no se
                // retira), o el usuario eligio «Seguir editando». En ese caso el plan sale del
                // relevo AHORA: un cierre normal posterior no debe encontrar nada que instalar.
                if let Some(plan) = self.handoff.withdraw() {
                    self.attempt = Attempt::Held(plan);
                    self.show_offer(toasts);
                }
                false
            }
        }
    }

    /// El hilo contesto. Devuelve si hay que cerrar ya.
    fn finish(
        &mut self,
        outcome: Outcome,
        toasts: &mut ToastsRes,
        session: Option<&mut ProjectSessionRes>,
    ) -> bool {
        let plan = match outcome {
            Outcome::Ready(plan) => plan,
            Outcome::Blocked(plan, why) => {
                self.attempt = Attempt::Held(plan);
                self.fail(why, toasts);
                return false;
            }
            Outcome::Failed(why) => {
                self.fail(why, toasts);
                return false;
            }
            Outcome::Cancelled => {
                self.show_offer(toasts);
                return false;
            }
        };
        // Con un proyecto abierto se pasa por la MISMA despedida que al cerrar la ventana.
        let saying_goodbye = session.and_then(|session| {
            session.begin_leave(AfterLeave::ExitForUpdate);
            session.leaving().map(Leaving::then)
        });
        // Si el usuario ya estaba cerrando por su cuenta, su destino no cambia (`begin_leave`): el
        // plan queda sin comprometer y el siguiente fotograma lo retira, igual que con «Seguir
        // editando».
        self.handoff.prepare(plan);
        self.attempt = Attempt::Leaving;
        if let Some(o) = &self.offer {
            toasts.remove_update(&o.tag);
        }
        saying_goodbye.is_none()
    }
}

fn show_phase(toasts: &mut ToastsRes, tag: &str, phase: Phase) {
    match phase {
        Phase::Downloading { done, total } => toasts.show_update_progress(tag, done, total),
        Phase::Checking => toasts.show_update_checking(tag),
    }
}

/// Lanza el hilo del intento.
fn spawn_job(
    job: InstallJob,
    held: Option<UpdatePlan>,
    tools: &Arc<InstallTools>,
    disk: &Arc<Mutex<()>>,
    start: Phase,
) -> std::io::Result<Running> {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let phase = Arc::new(Mutex::new(start));
    let (tools, disk) = (Arc::clone(tools), Arc::clone(disk));
    let (its_cancel, its_phase) = (Arc::clone(&cancel), Arc::clone(&phase));
    // Se lee AQUI, en el hilo que lanza: es el del test, y el hilo nuevo no hereda su valor.
    #[cfg(test)]
    let retention = tests::RETENCION_AL_ACABAR.with(Cell::get);
    std::thread::Builder::new().name("update-install".to_string()).spawn(move || {
        let set_phase = |now| *lock(&its_phase) = now;
        // Si ya nadie escucha, el resultado se suelta aqui mismo (y con el, su archivo).
        //
        // El extremo del canal se suelta AQUI, dentro de `deliver` y por tanto con el candado del
        // disco tomado, no al acabar el hilo. `std` libera lo que quedo en el canal en quien suelte
        // el ULTIMO de los dos extremos: si el hilo soltara el suyo despues del candado, `cancel`
        // (que suelta el otro) podia volver con el plan aun vivo y que se borrase luego desde el
        // hilo, SIN candado, pisando lo que escribiera un intento nuevo con el mismo nombre.
        let tx = Cell::new(Some(tx));
        let deliver = |outcome| {
            if let Some(tx) = tx.take() {
                drop(tx.send(outcome));
            }
        };
        run_job(&job, held, &tools, &set_phase, &its_cancel, &disk, &deliver);
        #[cfg(test)]
        if let Some(retention) = retention {
            std::thread::sleep(retention);
        }
    })?;
    Ok(Running { rx: Mutex::new(rx), cancel, phase, shown: start })
}

#[cfg(test)]
mod tests;
