//! La SESIÓN del proyecto abierto: a qué proyecto del almacén pertenece el
//! documento que hay en memoria y si lo que hay en disco está al día.
//!
//! Es el albarán que une el editor con el almacén: sin él, «guardar» no sabe
//! ADÓNDE escribir. Mientras no hay proyecto del almacén (el arranque actual,
//! `AppScreen::Editor(None)`), la sesión está VACÍA y nada de este módulo actúa:
//! el autoguardado global de siempre sigue siendo el único.
//!
//! Regla de oro: el autoguardado escribe SIEMPRE al proyecto de la sesión y con
//! la huella que se leyó al abrirlo (`expected`), de modo que si otra ventana
//! guardó antes recibimos `Conflict` en vez de pisarla (INV-3).

use bevy::prelude::*;
use bevy::window::{WindowCloseRequested, WindowPlugin};
use bevy_egui::egui;
use editor_core::document::EditorDocument;
use formats::project::ViewPrefs;
use project_store::{Fingerprint, ProjectId, StoreError, ThumbPolicy};

use crate::app_screen::AppScreenRes;
use crate::editor_ui::{EditorDocumentRes, EditorViewRes};
use crate::project_store::{
    poll_store_replies, ReqId, StoreClientRes, StoreEnvelope, StoreReply, StoreReplyMsg,
    StoreRequest,
};

/// Cada cuánto se mira si hay algo que guardar.
pub const AUTOSAVE_PERIOD_SECS: f32 = 20.0;

/// Cada cuánto, como mínimo, el autoguardado vuelve a regenerar la miniatura (cuesta ~150 ms en
/// el hilo principal de la web: una vez por minuto, no cada 20 s).
pub const THUMB_MIN_AGE_SECS: f32 = 60.0;

/// La política de miniatura de un autoguardado. `age` son los segundos desde que ESTA sesión
/// regeneró la miniatura por última vez (`None` = aún no): el primer autoguardado la regenera
/// (si no, una pestaña cerrada sin pasar por «‹ Proyectos» deja la miniatura de «en blanco») y
/// después, como mucho, una vez por [`THUMB_MIN_AGE_SECS`].
pub fn autosave_thumb(age: Option<f32>) -> ThumbPolicy {
    match age {
        Some(a) if a < THUMB_MIN_AGE_SECS => ThumbPolicy::Skip,
        _ => ThumbPolicy::regenerate(),
    }
}

/// Un guardado enviado y aún sin respuesta, con LO QUE se envió: al llegar la
/// respuesta, «lo guardado» es esto, no lo que haya en pantalla ya (el usuario
/// pudo seguir dibujando mientras tanto).
#[derive(Debug, Clone)]
struct InFlight {
    req: Option<ReqId>,
    document: EditorDocument,
    view: Option<ViewPrefs>,
    /// ¿Es el guardado de despedida (volver / cerrar)?
    for_leave: bool,
    /// ¿Es el guardado que fuerza «Exportar .origami»?
    for_export: bool,
}

/// Adónde se va al terminar de despedirse del proyecto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterLeave {
    /// A la lista de proyectos.
    ToProjects,
    /// Cerrar la aplicación.
    Exit,
    /// Cerrar la aplicación PARA ACTUALIZARLA («Actualizar ahora»). Se despide exactamente igual
    /// que [`AfterLeave::Exit`]; lo único distinto es que, al terminar, anuncia [`ExitForUpdate`].
    ExitForUpdate,
    /// Empezar un proyecto nuevo (guardando antes el actual): «Proyecto nuevo» del
    /// menú Archivo con un proyecto del almacén abierto.
    NewProject,
}

impl AfterLeave {
    /// ¿Termina cerrando la aplicación? Quien pregunte «¿se está saliendo?» pregunta ESTO, no
    /// compara con `Exit`: salir para actualizar es salir.
    pub fn exits(self) -> bool {
        matches!(self, AfterLeave::Exit | AfterLeave::ExitForUpdate)
    }
}

/// La despedida del proyecto abierto: guardar, liberar y soltar la sesión.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaving {
    then: AfterLeave,
    /// El guardado de despedida ya se confirmó.
    saved: bool,
    /// Segundos desde que se pidió (para el tope al cerrar la ventana).
    waited: f32,
    /// El guardado de despedida falló: se queda en el editor con aviso.
    failed: Option<String>,
    /// El usuario pulsó «Volver sin guardar» y falta su confirmación.
    confirming_discard: bool,
    /// Confirmado: se sale tirando lo no guardado.
    discard: bool,
    /// Falta pedir el foco para la opción segura de la confirmación.
    focus_cancel: bool,
}

impl Leaving {
    pub fn then(&self) -> AfterLeave {
        self.then
    }

    /// ¿Esta despedida termina cerrando la aplicación (sin más, o para actualizarla)?
    pub fn exits(&self) -> bool {
        self.then.exits()
    }

    /// El motivo por el que no se pudo guardar al despedirse.
    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    pub fn confirming_discard(&self) -> bool {
        self.confirming_discard
    }
}

/// Lo que toca hacer en este fotograma para despedirse del proyecto.
#[derive(Debug, Clone, PartialEq)]
pub enum LeaveStep {
    /// Nada: esperando una respuesta o una decisión del usuario.
    Wait,
    /// Enviar este guardado de despedida (y llamar a `attach` con su id).
    Submit(StoreRequest),
    /// Listo: la sesión ya quedó vacía. Quien llama libera el proyecto, borra
    /// la sesión activa del almacén y ejecuta `then`.
    Finish { id: ProjectId, then: AfterLeave },
}

/// La aplicación se cierra para ACTUALIZARSE: el proyecto ya se guardó y se soltó, y `AppExit` va
/// escrito en el mismo fotograma. Neutro a propósito: este módulo (que también compila para la
/// web) no sabe qué se hará después; quien prepara la actualización lo escucha.
///
/// Solo existe si la despedida TERMINÓ: mientras se guarda, si falla o si el usuario elige
/// «Seguir editando», no se escribe.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitForUpdate;

/// Lo que dice el indicador del encabezado del editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveIndicator {
    Saved,
    Saving,
    Unsaved,
    ReadOnly,
    Error,
}

impl SaveIndicator {
    pub fn label(self) -> &'static str {
        match self {
            SaveIndicator::Saved => "Guardado",
            SaveIndicator::Saving => "Guardando…",
            SaveIndicator::Unsaved => "Sin guardar",
            SaveIndicator::ReadOnly => "Solo lectura",
            SaveIndicator::Error => "Error",
        }
    }
}

/// Un botón del encabezado del proyecto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderAction {
    /// «‹ Proyectos».
    Back,
    /// Tras fallar la despedida: volver a intentarlo.
    RetryLeave,
    /// Tras fallar la despedida por un conflicto: pisar y volver.
    OverwriteLeave,
    /// Tras fallar la despedida: quedarse editando.
    KeepEditing,
    /// «Volver sin guardar» (pide confirmación).
    AskDiscard,
    ConfirmDiscard,
    CancelDiscard,
    /// Al cerrar con el guardado fallido: sacar a un archivo la versión de la pantalla.
    ExportMine,
}

impl HeaderAction {
    pub fn label(self) -> &'static str {
        match self {
            HeaderAction::Back => "‹ Proyectos",
            HeaderAction::RetryLeave => "Reintentar",
            HeaderAction::OverwriteLeave => "Sobrescribir y volver",
            HeaderAction::KeepEditing => "Seguir editando",
            HeaderAction::AskDiscard => "Volver sin guardar",
            HeaderAction::ConfirmDiscard => "Sí, descartar los cambios",
            HeaderAction::CancelDiscard => "Cancelar",
            HeaderAction::ExportMine => "Exportar mi versión…",
        }
    }
}

/// Cuánto se espera al almacén al cerrar la ventana antes de salir igualmente.
pub const EXIT_WAIT_SECS: f32 = 2.0;

/// Cuánto se espera al almacén al volver a la lista antes de avisar de que no
/// responde (sin cambiar de pantalla ni descartar nada).
pub const BACK_WAIT_SECS: f32 = 5.0;

/// El aviso cuando el almacén no contesta a tiempo al volver.
const STORE_UNRESPONSIVE: &str =
    "El almacén de proyectos no responde. Tu trabajo sigue aquí, en memoria.";

/// Por qué el último guardado no se completó. El documento SIGUE en memoria
/// (INV-3): esto solo decide qué le dice la interfaz al usuario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveProblem {
    /// Otra ventana guardó antes: la huella del disco no es la que teníamos.
    Conflict { current: Fingerprint },
    /// El proyecto se movió a la papelera desde otra ventana.
    InTrash,
    /// El proyecto ya no existe (se purgó o se borró desde otra ventana): no hay a dónde
    /// guardar; solo copiar o exportar lo que hay en memoria.
    Gone,
    /// Fallo de disco, cuota u otro: se reintenta en el siguiente periodo.
    Failed(String),
    /// Otra pestaña tiene el archivo ocupado (S3): se reintenta en el siguiente periodo
    /// sin alarmar al usuario.
    Busy,
}

impl SaveProblem {
    /// El texto que ve el usuario.
    pub fn describe(&self) -> String {
        match self {
            SaveProblem::Conflict { .. } => "Este proyecto cambió en otra ventana.".into(),
            SaveProblem::InTrash => {
                "Este proyecto se movió a la papelera desde otra ventana.".into()
            }
            SaveProblem::Gone => "Este proyecto ya no existe.".into(),
            SaveProblem::Failed(why) => why.clone(),
            SaveProblem::Busy => StoreError::Busy.to_string(),
        }
    }
}

/// En qué punto está «Exportar .origami…» (guardar lo pendiente y luego pedir los bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum ExportPhase {
    #[default]
    Idle,
    /// Pedido: falta decidir si hay que guardar antes.
    Wanted,
    /// Se envió el guardado forzado y se espera su respuesta.
    Saving,
    /// Se pidieron los bytes (con el id de la petición cuando ya se envió).
    Exporting(Option<ReqId>),
}

/// Lo de la sesión que afecta a la petición de guardado de emergencia (ver
/// [`ProjectSessionRes::hide_key`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HideKey {
    id: Option<ProjectId>,
    writable: bool,
    in_flight: bool,
    blocked: bool,
    leaving: bool,
    fingerprint: Option<Fingerprint>,
}

/// El proyecto abierto en el editor. Vacío (`id == None`) = sin proyecto.
#[derive(Resource, Debug, Default)]
pub struct ProjectSessionRes {
    id: Option<ProjectId>,
    writable: bool,
    fingerprint: Option<Fingerprint>,
    last_saved: Option<EditorDocument>,
    last_view: Option<ViewPrefs>,
    in_flight: Option<InFlight>,
    problem: Option<SaveProblem>,
    leaving: Option<Leaving>,
    /// El usuario pidió «Sobrescribir» desde el banner del conflicto.
    overwrite_requested: bool,
    elapsed: f32,
    /// Segundos desde que el autoguardado de esta sesión regeneró la miniatura (`None` = aún no).
    thumb_age: Option<f32>,
    /// Nombre del proyecto en el almacén (para nombrar el archivo al exportar).
    name: String,
    export: ExportPhase,
    export_result: Option<Result<Vec<u8>, String>>,
    /// Renombrado en línea desde el encabezado.
    rename: crate::rename::RenameState,
    rename_focus_pending: bool,
    /// La petición de `rename` ya decidida, a la espera de que un sistema la envíe.
    rename_request: Option<StoreRequest>,
    rename_req: Option<ReqId>,
    /// Lo que el encabezado dice del último renombrado (vacío revertido, fallo).
    rename_notice: Option<String>,
    /// Flujos de recuperación (T17.2): «Abrir igualmente», copia y exportar lo propio.
    recover: recover::RecoverState,
}

impl ProjectSessionRes {
    /// Abre la sesión de un proyecto recién cargado: lo que hay en disco ES el
    /// documento recibido, así que nada está «sin guardar».
    pub fn begin(
        id: ProjectId,
        writable: bool,
        fingerprint: Fingerprint,
        document: EditorDocument,
        view: Option<ViewPrefs>,
    ) -> Self {
        ProjectSessionRes {
            id: Some(id),
            writable,
            fingerprint: Some(fingerprint),
            last_saved: Some(document),
            last_view: view,
            in_flight: None,
            problem: None,
            leaving: None,
            overwrite_requested: false,
            elapsed: 0.0,
            thumb_age: None,
            name: String::new(),
            export: ExportPhase::Idle,
            export_result: None,
            rename: crate::rename::RenameState::default(),
            rename_focus_pending: false,
            rename_request: None,
            rename_req: None,
            rename_notice: None,
            recover: recover::RecoverState::default(),
        }
    }

    /// Le pone nombre a la sesión recién abierta.
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Pide exportar el proyecto a un `.origami` (guardando antes lo que haya).
    pub fn request_export(&mut self) {
        if self.id.is_some() && self.export == ExportPhase::Idle {
            self.export = ExportPhase::Wanted;
            self.export_result = None;
        }
    }

    /// Un paso del export; devuelve la petición que toca enviar (y hay que `attach`ar).
    pub fn export_step(
        &mut self,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
    ) -> Option<StoreRequest> {
        if self.export != ExportPhase::Wanted {
            return None;
        }
        let id = self.id?;
        // Un guardado en vuelo se espera: no se solapan dos `Save`.
        if self.in_flight.is_some() {
            return None;
        }
        // En solo lectura no hay nada propio que guardar: se exporta lo que hay.
        let must_save =
            self.writable && (self.needs_save(document, view) || self.problem.is_some());
        if must_save {
            self.export = ExportPhase::Saving;
            let request = self.save_request(document, view, ThumbPolicy::Skip, false);
            if let Some(flight) = &mut self.in_flight {
                flight.for_export = true;
            }
            return request;
        }
        self.export = ExportPhase::Exporting(None);
        Some(StoreRequest::Export { id })
    }

    /// El resultado del export, una sola vez.
    pub fn take_export_result(&mut self) -> Option<Result<Vec<u8>, String>> {
        self.export_result.take()
    }

    pub fn id(&self) -> Option<ProjectId> {
        self.id
    }

    pub fn is_active(&self) -> bool {
        self.id.is_some()
    }

    pub fn writable(&self) -> bool {
        self.writable
    }

    /// ¿Se puede editar el documento? Sin proyecto del almacén, sí (el editor de
    /// siempre); con uno, solo si se abrió escribible.
    pub fn allows_edits(&self) -> bool {
        self.id.is_none() || self.writable
    }

    /// Lo último que se guardó (o se abrió): el documento al que vuelve un proyecto
    /// de solo lectura si algo lo toca.
    pub fn last_saved(&self) -> Option<&EditorDocument> {
        self.last_saved.as_ref()
    }

    pub fn fingerprint(&self) -> Option<Fingerprint> {
        self.fingerprint
    }

    pub fn has_in_flight(&self) -> bool {
        self.in_flight.is_some()
    }

    /// Un conflicto o una papelera NO se arreglan reintentando: hace falta que el
    /// usuario decida. Un fallo de disco sí puede ser transitorio.
    fn blocks_autosave(&self) -> bool {
        matches!(
            self.problem,
            Some(SaveProblem::Conflict { .. } | SaveProblem::InTrash | SaveProblem::Gone)
        )
    }

    pub fn problem(&self) -> Option<&SaveProblem> {
        self.problem.as_ref()
    }

    /// Aplica la respuesta del almacén a un guardado. Las que no son de nuestro
    /// guardado en vuelo se ignoran (devuelve `false`).
    pub fn on_reply(&mut self, reply: &StoreEnvelope) -> bool {
        if self.on_rename_reply(reply) {
            return true;
        }
        if self.recover.restore_req.is_some() && self.on_restore_reply(reply) {
            return true;
        }
        if self.recover.copy != recover::CopyPhase::Idle && self.on_copy_reply(reply) {
            return true;
        }
        if let ExportPhase::Exporting(Some(req)) = self.export {
            if reply.id == req {
                self.export = ExportPhase::Idle;
                self.export_result = Some(match &reply.result {
                    Ok(StoreReply::Exported(bytes)) => Ok(bytes.clone()),
                    Ok(_) => Err("respuesta inesperada del almacén".to_string()),
                    Err(e) => Err(format!("No se pudo exportar el proyecto: {e}")),
                });
                return true;
            }
        }
        let Some(flight) = &self.in_flight else { return false };
        if flight.req != Some(reply.id) {
            return false;
        }
        let flight = self.in_flight.take().expect("comprobado arriba");
        let for_leave = flight.for_leave;
        let for_export = flight.for_export;
        // Si el guardado previo al export falla, se entrega la versión de MEMORIA.
        let memory = for_export.then(|| (flight.document.clone(), flight.view));
        match &reply.result {
            Ok(StoreReply::Saved(saved)) => {
                self.fingerprint = Some(saved.fingerprint);
                self.last_saved = Some(flight.document);
                self.last_view = flight.view;
                self.problem = None;
            }
            Err(StoreError::Conflict { current }) => {
                self.problem = Some(SaveProblem::Conflict { current: *current });
            }
            Err(StoreError::InTrash) => self.problem = Some(SaveProblem::InTrash),
            Err(StoreError::NotFound) => self.problem = Some(SaveProblem::Gone),
            Err(StoreError::Busy) => self.problem = Some(SaveProblem::Busy),
            Err(other) => self.problem = Some(SaveProblem::Failed(other.to_string())),
            // Una respuesta de otro tipo a un Save no existe; se deja como error.
            Ok(_) => self.problem = Some(SaveProblem::Failed("respuesta inesperada".into())),
        }
        if for_export {
            match &self.problem {
                None => self.export = ExportPhase::Wanted,
                Some(_) => {
                    // Justo cuando el guardado falla es cuando el usuario necesita
                    // sacar su trabajo: se entrega lo de la pantalla, no lo del disco.
                    self.export = ExportPhase::Idle;
                    self.export_result = Some(match memory {
                        Some((document, view)) => {
                            Ok(formats::project::save_project(&self.name, &document, view)
                                .into_bytes())
                        }
                        None => Err("No se pudo guardar el proyecto antes de exportarlo.".into()),
                    });
                }
            }
        }
        if for_leave {
            if let Some(leaving) = &mut self.leaving {
                match &self.problem {
                    None => {
                        leaving.saved = true;
                        // Si el aviso era «no responde», la respuesta tardía lo anula.
                        leaving.failed = None;
                    }
                    Some(problem) => leaving.failed = Some(problem.describe()),
                }
            }
        }
        true
    }

    /// El id del guardado en vuelo, si ya se envió.
    pub fn in_flight_req(&self) -> Option<ReqId> {
        self.in_flight.as_ref().and_then(|f| f.req)
    }

    /// ¿Difiere el DOCUMENTO de lo último guardado? La vista (cámara, foco de un fallo, zoom)
    /// NO cuenta: enfocar o mover la cámara no es editar y dejaba la barra en «Sin guardar»
    /// sin que nadie tocara nada. La vista viaja con el siguiente guardado real.
    pub fn is_dirty(&self, document: &EditorDocument, _view: Option<ViewPrefs>) -> bool {
        self.last_saved.as_ref() != Some(document)
    }

    /// ¿Hay algo que ESCRIBIR? El documento o la vista difieren de lo guardado. Decide el
    /// autoguardado (cada `AUTOSAVE_PERIOD_SECS`, sin escrituras extra) y la despedida; la
    /// etiqueta «Sin guardar» usa [`Self::is_dirty`], que ignora la vista.
    pub fn needs_save(&self, document: &EditorDocument, view: Option<ViewPrefs>) -> bool {
        self.is_dirty(document, view) || self.last_view != view
    }

    /// Avanza el reloj del autoguardado `dt` segundos. Si toca guardar (pasó el
    /// periodo, hay proyecto, se puede escribir, no hay otro guardado en vuelo y
    /// el documento cambió) devuelve la petición `Save` y anota su instantánea
    /// como «en vuelo»; quien la envíe debe llamar a [`Self::attach`] con su id.
    pub fn tick(
        &mut self,
        dt: f32,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
    ) -> Option<StoreRequest> {
        if self.overwrite_requested {
            self.overwrite_requested = false;
            return self.overwrite(document, view);
        }
        self.elapsed += dt;
        if let Some(age) = &mut self.thumb_age {
            *age += dt;
        }
        if self.elapsed < AUTOSAVE_PERIOD_SECS {
            return None;
        }
        self.elapsed = 0.0;
        if !self.writable
            || self.in_flight.is_some()
            || self.blocks_autosave()
            || self.leaving.is_some()
            || !self.needs_save(document, view)
        {
            return None;
        }
        let thumb = autosave_thumb(self.thumb_age);
        if thumb != ThumbPolicy::Skip {
            self.thumb_age = Some(0.0);
        }
        self.save_request(document, view, thumb, false)
    }

    /// «Sobrescribir» tras un conflicto: guarda YA lo que hay en pantalla sin
    /// exigir la huella (la decisión es del usuario). No hace nada si no se puede.
    pub fn overwrite(
        &mut self,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
    ) -> Option<StoreRequest> {
        if !self.writable || self.in_flight.is_some() {
            return None;
        }
        self.problem = None;
        self.fingerprint = None;
        self.save_request(document, view, ThumbPolicy::Skip, false)
    }

    /// El guardado de EMERGENCIA al ocultarse o cerrarse la página (PM-AUTO-1, web):
    /// el mismo criterio que el autoguardado (se puede escribir, ningún otro
    /// guardado en vuelo, sin problema que bloquee, sin despedida en curso, el
    /// documento cambió) pero SIN esperar al periodo y sin miniatura, para que
    /// quepa en el poco tiempo que le queda a la página. No cambia el estado: quien
    /// lo envíe de verdad debe llamar a [`Self::adopt_hide_save`].
    pub fn hide_save(
        &self,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
    ) -> Option<StoreRequest> {
        let id = self.id?;
        if !self.writable
            || self.in_flight.is_some()
            || self.blocks_autosave()
            || self.leaving.is_some()
            || !self.needs_save(document, view)
        {
            return None;
        }
        Some(StoreRequest::Save {
            id,
            document: Box::new(document.clone()),
            view,
            expected: self.fingerprint,
            thumb: ThumbPolicy::Skip,
        })
    }

    /// Resume lo de la sesión que decide si hay petición de emergencia y cuál es:
    /// si cambia, hay que recalcularla; si no, lo ya preparado sigue valiendo. El
    /// documento y la vista se vigilan aparte. NO incluye el reloj del autoguardado.
    pub fn hide_key(&self) -> HideKey {
        HideKey {
            id: self.id,
            writable: self.writable,
            in_flight: self.in_flight.is_some(),
            blocked: self.blocks_autosave(),
            leaving: self.leaving.is_some(),
            fingerprint: self.fingerprint,
        }
    }

    /// ¿La petición de emergencia ya preparada es exactamente la que se prepararía
    /// ahora? Compara sin copiar el documento.
    pub fn hide_request_is_current(
        &self,
        request: &StoreRequest,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
    ) -> bool {
        let StoreRequest::Save { id, document: armed, view: armed_view, expected, .. } = request
        else {
            return false;
        };
        self.id == Some(*id)
            && *expected == self.fingerprint
            && *armed_view == view
            && **armed == *document
    }

    /// Anota como «en vuelo» un guardado de emergencia que ya salió (por el id
    /// reservado `req`), para que su respuesta ponga al día la huella. Si ya había
    /// otro guardado en vuelo no hace nada y devuelve `false`.
    pub fn adopt_hide_save(&mut self, req: ReqId, request: &StoreRequest) -> bool {
        let StoreRequest::Save { document, view, .. } = request else { return false };
        if self.in_flight.is_some() {
            return false;
        }
        self.in_flight = Some(InFlight {
            req: Some(req),
            document: (**document).clone(),
            view: *view,
            for_leave: false,
            for_export: false,
        });
        true
    }

    /// El estado del guardado para el encabezado. `None` sin proyecto abierto.
    /// Manda lo más importante: solo lectura, luego un guardado en vuelo (también
    /// un reintento tras un error) y luego el error pendiente.
    pub fn indicator(
        &self,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
    ) -> Option<SaveIndicator> {
        self.id?;
        Some(if !self.writable {
            SaveIndicator::ReadOnly
        } else if self.in_flight.as_ref().is_some_and(|f| {
            // Un guardado de SOLO la vista es silencioso: la etiqueta no parpadea.
            f.for_leave || f.for_export || self.is_dirty(document, view) || f.document != *document
        }) {
            SaveIndicator::Saving
        } else if self.in_flight.is_some() && self.problem.is_none() {
            SaveIndicator::Saved
        } else if matches!(self.problem, Some(SaveProblem::Busy)) {
            // Otra pestaña lo tiene ocupado: no es un error, se reintenta solo.
            SaveIndicator::Unsaved
        } else if self.problem.is_some() {
            SaveIndicator::Error
        } else if self.is_dirty(document, view) {
            SaveIndicator::Unsaved
        } else {
            SaveIndicator::Saved
        })
    }

    /// El texto largo del problema, para mostrarlo junto al indicador.
    pub fn problem_text(&self) -> Option<String> {
        self.problem.as_ref().map(SaveProblem::describe)
    }

    /// Los botones que toca enseñar en el encabezado ahora mismo.
    pub fn header_actions(&self) -> Vec<HeaderAction> {
        if self.id.is_none() {
            return Vec::new();
        }
        let conflict = matches!(self.problem, Some(SaveProblem::Conflict { .. }));
        let Some(leaving) = &self.leaving else {
            // «Sobrescribir» ante un conflicto vive en el banner (T17.2), con las demás salidas.
            return vec![HeaderAction::Back];
        };
        if leaving.failed.is_none() {
            // Guardando para salir: no hay nada que pulsar.
            return Vec::new();
        }
        if leaving.confirming_discard {
            return vec![HeaderAction::ConfirmDiscard, HeaderAction::CancelDiscard];
        }
        let mut actions = vec![HeaderAction::RetryLeave];
        if conflict {
            actions.push(HeaderAction::OverwriteLeave);
        }
        // Al cerrar, lo propio se puede sacar a un archivo antes de decidir.
        if leaving.exits() {
            actions.push(HeaderAction::ExportMine);
        }
        actions.push(HeaderAction::KeepEditing);
        actions.push(HeaderAction::AskDiscard);
        actions
    }

    /// Ejecuta un botón del encabezado.
    pub fn apply(&mut self, action: HeaderAction) {
        match action {
            HeaderAction::Back => {
                self.begin_leave(AfterLeave::ToProjects);
            }
            HeaderAction::RetryLeave => self.retry_leave(false),
            HeaderAction::OverwriteLeave => self.retry_leave(true),
            HeaderAction::KeepEditing => self.cancel_leave(),
            HeaderAction::AskDiscard => self.ask_discard(),
            HeaderAction::ConfirmDiscard => self.confirm_discard(),
            HeaderAction::CancelDiscard => self.cancel_discard(),
            HeaderAction::ExportMine => self.recover.export_mine = true,
        }
    }

    /// El texto de un botón del encabezado en el contexto actual: «descartar» dice
    /// «Salir» al cerrar la aplicación y «Volver» al ir a la lista.
    pub fn action_label(&self, action: HeaderAction) -> &'static str {
        let exiting = self.leaving.as_ref().is_some_and(Leaving::exits);
        match (action, exiting) {
            (HeaderAction::AskDiscard, true) => "Salir sin guardar",
            (HeaderAction::ConfirmDiscard, true) => "Sí, salir sin guardar",
            _ => action.label(),
        }
    }

    /// ¿Toca pedir el foco para la opción segura de la confirmación? Una sola vez.
    pub fn take_focus_cancel(&mut self) -> bool {
        self.leaving.as_mut().is_some_and(|l| std::mem::take(&mut l.focus_cancel))
    }

    pub fn leaving(&self) -> Option<&Leaving> {
        self.leaving.as_ref()
    }

    /// Pide despedirse del proyecto (volver a la lista o cerrar la aplicación).
    /// Sin proyecto no hay de qué despedirse (`false`). Si ya se está saliendo
    /// hacia la lista y llega un cierre (de ventana, o para actualizar), el cierre manda.
    pub fn begin_leave(&mut self, then: AfterLeave) -> bool {
        if self.id.is_none() {
            return false;
        }
        self.cancel_unsent_copy();
        match &mut self.leaving {
            Some(leaving) => {
                // Entre dos salidas manda la PRIMERA: cerrar la ventana no degrada una salida
                // para actualizar, y una descarga que termina no convierte un cierre en marcha
                // en una instalación.
                if then.exits() && !leaving.then.exits() {
                    leaving.then = then;
                    leaving.waited = 0.0;
                }
            }
            None => {
                self.leaving = Some(Leaving {
                    then,
                    saved: false,
                    waited: 0.0,
                    failed: None,
                    confirming_discard: false,
                    discard: false,
                    focus_cancel: false,
                });
            }
        }
        true
    }

    /// Un paso de la despedida. Se llama cada fotograma mientras `leaving()` sea
    /// `Some`.
    pub fn leave_step(
        &mut self,
        dt: f32,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
    ) -> LeaveStep {
        let Some(id) = self.id else { return LeaveStep::Wait };
        // Qué hay en juego se mide ANTES de tomar `leaving` (préstamo mutable).
        let dirty = self.needs_save(document, view);
        let copying = self.copy_in_flight();
        let Some(leaving) = &mut self.leaving else { return LeaveStep::Wait };
        leaving.waited += dt;
        let then = leaving.then;
        // Con una «Guardar como copia» a medias no se sale: se dejaría una copia vacía en
        // la lista. Se espera a que termine (tiene tope, como todo lo demás).
        let copy_limit = if then.exits() { EXIT_WAIT_SECS } else { BACK_WAIT_SECS };
        if copying && leaving.waited < copy_limit {
            return LeaveStep::Wait;
        }
        // Al cerrar la ventana solo se sale sin avisar si NO hay nada que perder
        // (W1, INV-3): con cambios sin guardar, un fallo o un almacén que no
        // contesta dejan la ventana abierta con aviso; salir lo decide el usuario.
        let nothing_at_risk = then.exits()
            && !dirty
            && (leaving.waited >= EXIT_WAIT_SECS || leaving.failed.is_some());
        let nothing_to_save = !self.writable;
        if nothing_at_risk || leaving.discard || nothing_to_save {
            return self.finish_leave(id, then);
        }
        // Ni volver a la lista ni cerrar esperan para siempre: pasado su tope se
        // avisa (sin soltar ni descartar nada) y se ofrece lo mismo que ante un fallo.
        let limit = if then.exits() { EXIT_WAIT_SECS } else { BACK_WAIT_SECS };
        if self.in_flight.is_some() && leaving.failed.is_none() && leaving.waited >= limit {
            leaving.failed = Some(STORE_UNRESPONSIVE.to_string());
            return LeaveStep::Wait;
        }
        if leaving.failed.is_some() || self.in_flight.is_some() {
            return LeaveStep::Wait;
        }
        if leaving.saved && !self.needs_save(document, view) {
            return self.finish_leave(id, then);
        }
        // Guardar al despedirse regenera la miniatura (solo aquí y al crear).
        match self.save_request(document, view, ThumbPolicy::regenerate(), true) {
            Some(request) => LeaveStep::Submit(request),
            None => LeaveStep::Wait,
        }
    }

    /// La despedida terminó: la sesión queda VACÍA, de modo que nada vuelva a
    /// escribir en este proyecto (ni un vacío por encima, al entrar en otro).
    fn finish_leave(&mut self, id: ProjectId, then: AfterLeave) -> LeaveStep {
        *self = ProjectSessionRes::default();
        LeaveStep::Finish { id, then }
    }

    /// «Reintentar» tras un fallo al despedirse. Con `overwrite`, ignorando la
    /// huella (el usuario eligió pisar lo de la otra ventana).
    pub fn retry_leave(&mut self, overwrite: bool) {
        if let Some(leaving) = &mut self.leaving {
            leaving.failed = None;
            leaving.confirming_discard = false;
            leaving.waited = 0.0;
            self.problem = None;
            if overwrite {
                self.fingerprint = None;
            }
        }
    }

    /// «Seguir editando»: abandona la despedida fallida.
    pub fn cancel_leave(&mut self) {
        if self.leaving.as_ref().is_some_and(|l| l.failed.is_some()) {
            self.leaving = None;
        }
    }

    /// «Volver sin guardar»: pide confirmación (no descarta nada todavía).
    pub fn ask_discard(&mut self) {
        if let Some(leaving) = self.leaving.as_mut().filter(|l| l.failed.is_some()) {
            leaving.confirming_discard = true;
            leaving.focus_cancel = true;
        }
    }

    pub fn cancel_discard(&mut self) {
        if let Some(leaving) = &mut self.leaving {
            leaving.confirming_discard = false;
        }
    }

    /// Confirma descartar lo no guardado. Solo vale tras [`Self::ask_discard`].
    pub fn confirm_discard(&mut self) {
        if let Some(leaving) = self.leaving.as_mut().filter(|l| l.confirming_discard) {
            leaving.discard = true;
        }
    }

    // ---- Renombrado desde el encabezado (T15.4) ----

    /// Empieza a editar el nombre del proyecto abierto. No si no hay proyecto o si
    /// está abierto en solo lectura (otra ventana lo tiene).
    pub fn begin_rename(&mut self) -> bool {
        let Some(id) = self.id.filter(|_| self.writable) else { return false };
        self.rename.begin(id, &self.name);
        self.rename_focus_pending = true;
        self.rename_notice = None;
        true
    }

    pub fn is_renaming(&self) -> bool {
        self.rename.is_editing()
    }

    pub fn rename_text(&self) -> Option<&str> {
        self.rename.buffer()
    }

    pub fn set_rename_text(&mut self, text: &str) {
        self.rename.set_buffer(text);
    }

    /// Enter o perder el foco. Deja UNA petición de `rename` lista (o un aviso).
    pub fn confirm_rename(&mut self) {
        use crate::rename::RenameOutcome;
        match self.rename.confirm() {
            RenameOutcome::Rename { id, name } => {
                self.rename_request = Some(StoreRequest::Rename { id, name });
            }
            RenameOutcome::Reverted { notice } => self.rename_notice = Some(notice),
            RenameOutcome::Nothing | RenameOutcome::Unchanged => {}
        }
    }

    pub fn cancel_rename(&mut self) {
        self.rename.cancel();
    }

    /// La petición de `rename` pendiente de enviar.
    pub fn take_rename_request(&mut self) -> Option<StoreRequest> {
        self.rename_request.take()
    }

    /// Anota el id con el que se envió el `rename`.
    pub fn attach_rename(&mut self, req: ReqId) {
        self.rename_req = Some(req);
    }

    pub fn rename_notice(&self) -> Option<&str> {
        self.rename_notice.as_deref()
    }

    /// La respuesta al `rename` enviado desde el encabezado.
    fn on_rename_reply(&mut self, reply: &StoreEnvelope) -> bool {
        if self.rename_req != Some(reply.id) {
            return false;
        }
        self.rename_req = None;
        match &reply.result {
            Ok(StoreReply::Renamed(meta)) if Some(meta.id) == self.id => {
                self.name = meta.name.as_str().to_string();
                self.rename_notice = None;
            }
            Ok(_) => {}
            Err(e) => self.rename_notice = Some(format!("No se pudo renombrar el proyecto: {e}")),
        }
        true
    }

    /// Anota el id con el que se envió el guardado en vuelo.
    pub fn attach(&mut self, req: ReqId) {
        if self.export == ExportPhase::Exporting(None) {
            self.export = ExportPhase::Exporting(Some(req));
            return;
        }
        if let Some(flight) = &mut self.in_flight {
            flight.req = Some(req);
        }
    }

    fn save_request(
        &mut self,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
        thumb: ThumbPolicy,
        for_leave: bool,
    ) -> Option<StoreRequest> {
        let id = self.id?;
        self.in_flight = Some(InFlight {
            req: None,
            document: document.clone(),
            view,
            for_leave,
            for_export: false,
        });
        Some(StoreRequest::Save {
            id,
            document: Box::new(document.clone()),
            view,
            expected: self.fingerprint,
            thumb,
        })
    }
}

/// Lo que Windows no admite en un nombre de archivo (y es mala idea en cualquier SO).
const INVALID_FILE_CHARS: [char; 9] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// ¿Reserva Windows este nombre? Cuenta lo anterior al primer punto («con.txt» también),
/// sin distinguir mayúsculas: CON, PRN, AUX, NUL, COM1–9 y LPT1–9.
fn is_reserved_windows_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_ascii_uppercase();
    match stem.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" => true,
        _ => {
            let numbered = |prefix: &str| {
                stem.strip_prefix(prefix).is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
            };
            numbered("COM") || numbered("LPT")
        }
    }
}

/// El nombre de archivo para exportar un proyecto.
pub fn export_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || INVALID_FILE_CHARS.contains(&c) { '_' } else { c })
        .collect();
    // Windows no admite puntos ni espacios al final de un nombre.
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']);
    // Nada (o solo puntos) no es un nombre de archivo utilizable.
    if cleaned.is_empty() {
        return "proyecto.origami".to_string();
    }
    if is_reserved_windows_name(cleaned) {
        return format!("_{cleaned}.origami");
    }
    format!("{cleaned}.origami")
}

/// La vista del editor tal como viaja en el `.origami`.
pub fn view_prefs(view: &EditorViewRes) -> Option<ViewPrefs> {
    view.0.map(|v| ViewPrefs { center: v.center, half_extent: v.half_extent })
}

/// El id de la ventana del aviso de cierre o despedida fallida.
pub(crate) const LEAVE_DIALOG_ID: &str = "leave_dialog";

/// Pinta el encabezado del proyecto (botón «‹ Proyectos», indicador de guardado
/// y las acciones del momento). Sin proyecto abierto no pinta NADA: el editor de
/// siempre queda igual.
pub fn paint_project_header(
    ui: &mut egui::Ui,
    session: &mut ProjectSessionRes,
    document: &EditorDocument,
    view: Option<ViewPrefs>,
) {
    let Some(indicator) = session.indicator(document, view) else { return };
    // Si la despedida falló, las salidas viven en un DIÁLOGO (con ajuste de línea), no
    // en esta fila, que a 800 px no cabe. Aquí queda solo el estado.
    let dialog = session.leave_dialog();
    let mut clicked = None;
    if dialog.is_none() {
        for action in session.header_actions() {
            let button = ui.button(session.action_label(action));
            if button.clicked() {
                clicked = Some(action);
            }
        }
    }
    paint_project_name(ui, session);
    let color = match indicator {
        SaveIndicator::Saved => egui::Color32::from_rgb(90, 160, 90),
        SaveIndicator::Saving | SaveIndicator::Unsaved => egui::Color32::from_rgb(200, 160, 60),
        SaveIndicator::ReadOnly => egui::Color32::GRAY,
        SaveIndicator::Error => egui::Color32::from_rgb(210, 70, 60),
    };
    let label = paint_indicator(ui, indicator, color);
    // El detalle (por qué falló) en un globo.
    if let Some(detail) = session.problem_text() {
        label.on_hover_text(&detail);
    }
    if let Some(dialog) = dialog {
        if let Some(action) = paint_leave_dialog(ui.ctx(), session, &dialog) {
            clicked = Some(action);
        }
    }
    if let Some(action) = clicked {
        session.apply(action);
    }
}

/// Todos los estados del indicador, para medir el más ancho.
const ALL_INDICATORS: [SaveIndicator; 5] = [
    SaveIndicator::Saved,
    SaveIndicator::Saving,
    SaveIndicator::Unsaved,
    SaveIndicator::ReadOnly,
    SaveIndicator::Error,
];

/// Ancho que reserva el indicador: el del texto MÁS LARGO de todos los estados, para que lo que
/// va después en la barra no salte al pasar de «Guardado» a «Sin guardar» o «Guardando…».
fn indicator_slot_width(ui: &egui::Ui) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    ALL_INDICATORS
        .iter()
        .map(|i| {
            ui.painter().layout_no_wrap(i.label().to_string(), font.clone(), egui::Color32::WHITE)
        })
        .map(|galley| galley.size().x)
        .fold(0.0, f32::max)
}

/// Pinta el indicador de guardado en un hueco de ancho fijo.
fn paint_indicator(
    ui: &mut egui::Ui,
    indicator: SaveIndicator,
    color: egui::Color32,
) -> egui::Response {
    let width = indicator_slot_width(ui);
    let height = ui.spacing().interact_size.y;
    ui.add_sized(
        [width, height],
        egui::Label::new(egui::RichText::new(indicator.label()).color(color)),
    )
}

/// Una línea del diálogo de despedida: el texto y si es una advertencia (en rojo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogLine {
    pub text: String,
    pub danger: bool,
}

/// El contenido del diálogo que sale cuando no se pudo guardar al despedirse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaveDialog {
    pub lines: Vec<DialogLine>,
    pub actions: Vec<HeaderAction>,
}

impl ProjectSessionRes {
    /// El diálogo de la despedida fallida (cerrar la ventana o volver a la lista con el
    /// guardado fallando, o sin respuesta del almacén). `None` si no toca.
    pub fn leave_dialog(&self) -> Option<LeaveDialog> {
        let leaving = self.leaving()?;
        let why = leaving.failed()?;
        let mut lines = vec![DialogLine { text: why.to_string(), danger: true }];
        if leaving.confirming_discard() {
            lines.push(DialogLine {
                text: "Se perderán los cambios sin guardar.".into(),
                danger: true,
            });
        } else if leaving.exits() {
            lines.push(DialogLine {
                text: "La aplicación sigue abierta para no perder tu trabajo.".into(),
                danger: false,
            });
        }
        Some(LeaveDialog { lines, actions: self.header_actions() })
    }
}

/// Pinta el diálogo centrado y devuelve el botón pulsado. El texto se ajusta al ancho
/// disponible (nunca más que la pantalla) y los botones pasan a otra fila si no caben.
/// El foco empieza en la salida segura: «Seguir editando» (o «Cancelar» al confirmar).
fn paint_leave_dialog(
    ctx: &egui::Context,
    session: &mut ProjectSessionRes,
    dialog: &LeaveDialog,
) -> Option<HeaderAction> {
    let mut pressed = None;
    let ancho = (ctx.content_rect().width() - 48.0).clamp(200.0, 460.0);
    egui::Window::new("No se pudo guardar tu trabajo")
        .id(egui::Id::new(LEAVE_DIALOG_ID))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_max_width(ancho);
            for line in &dialog.lines {
                let color = if line.danger {
                    egui::Color32::from_rgb(210, 70, 60)
                } else {
                    ui.visuals().text_color()
                };
                ui.add(egui::Label::new(egui::RichText::new(&line.text).color(color)).wrap());
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for action in &dialog.actions {
                    let button = ui.button(session.action_label(*action));
                    let safe =
                        matches!(action, HeaderAction::KeepEditing | HeaderAction::CancelDiscard);
                    if safe && !ctx.memory(|m| m.focused().is_some()) {
                        button.request_focus();
                    }
                    if *action == HeaderAction::CancelDiscard && session.take_focus_cancel() {
                        button.request_focus();
                    }
                    if button.clicked() {
                        pressed = Some(*action);
                    }
                }
            });
        });
    pressed
}

/// El nombre del proyecto en el encabezado: un clic para renombrarlo. Mientras
/// se edita: Enter o perder el foco confirman, Escape cancela.
fn paint_project_name(ui: &mut egui::Ui, session: &mut ProjectSessionRes) {
    if session.is_renaming() {
        let mut text = session.rename_text().unwrap_or_default().to_string();
        let edit = egui::TextEdit::singleline(&mut text)
            .char_limit(crate::rename::NAME_LIMIT)
            .desired_width(220.0);
        let response = ui.add(edit);
        if std::mem::take(&mut session.rename_focus_pending) {
            response.request_focus();
        }
        session.set_rename_text(&text);
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            session.cancel_rename();
        } else if response.lost_focus() {
            session.confirm_rename();
        }
        return;
    }
    let name = ui.add(
        egui::Label::new(egui::RichText::new(session.name()).strong()).sense(egui::Sense::click()),
    );
    if session.writable() {
        let name = name.on_hover_text("Clic para cambiar el nombre");
        if name.clicked() {
            session.begin_rename();
        }
    }
    if let Some(notice) = session.rename_notice() {
        ui.colored_label(egui::Color32::from_rgb(220, 170, 60), notice);
    }
}

/// Lo que el encabezado del editor necesita para pintar la sesión: un solo
/// parámetro de sistema en vez de tres (Bevy admite 16 por sistema).
#[derive(bevy::ecs::system::SystemParam)]
pub struct ProjectHeaderParams<'w> {
    session: ResMut<'w, ProjectSessionRes>,
    document: Res<'w, EditorDocumentRes>,
    view: Res<'w, EditorViewRes>,
}

impl ProjectHeaderParams<'_> {
    /// ¿Hay un proyecto del almacén abierto? Decide qué ofrece el menú Archivo.
    pub fn in_store_mode(&self) -> bool {
        self.session.is_active()
    }

    /// ¿Se puede modificar el documento abierto? (Falso en solo lectura.)
    pub fn allows_edits(&self) -> bool {
        self.session.allows_edits()
    }

    /// Pinta el encabezado del proyecto (nada si no hay proyecto abierto).
    pub fn paint(&mut self, ui: &mut egui::Ui) {
        let view = view_prefs(&self.view);
        paint_project_header(ui, &mut self.session, &self.document.0, view);
    }
}

/// Un `.origami` listo para entregar al usuario (la ventana de «Guardar como…»
/// la abre otro sistema, para poder probar este sin diálogos).
#[derive(Resource, Default, Debug)]
pub struct ExportReadyRes(pub Option<ExportReady>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportReady {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

/// «Exportar .origami…»: guarda lo pendiente, pide los bytes del archivo guardado
/// y los deja listos. Si algo falla, lo dice en la barra de estado.
pub fn project_export_driver(
    document: Res<EditorDocumentRes>,
    view: Res<EditorViewRes>,
    mut session: ResMut<ProjectSessionRes>,
    mut ready: ResMut<ExportReadyRes>,
    status: Option<ResMut<crate::file_io::FileStatusRes>>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    if let Some(mut client) = client {
        if let Some(request) = session.export_step(&document.0, view_prefs(&view)) {
            let req = client.submit(request);
            session.attach(req);
        }
    }
    match session.take_export_result() {
        Some(Ok(bytes)) => {
            ready.0 = Some(ExportReady { file_name: export_file_name(session.name()), bytes });
        }
        Some(Err(why)) => {
            if let Some(mut status) = status {
                status.0 = Some(why);
            }
        }
        None => {}
    }
}

/// Lleva adelante lo que el banner pidió: la copia (crear → guardar → soltar el
/// original, bloquear la copia) y «Exportar» MI versión. Corre en cualquier pantalla,
/// como el resto de conductores: un paso ya decidido no debe quedarse sin enviar.
pub fn project_recovery_driver(
    document: Res<EditorDocumentRes>,
    view: Res<EditorViewRes>,
    mut session: ResMut<ProjectSessionRes>,
    mut ready: ResMut<ExportReadyRes>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    let view = view_prefs(&view);
    if let Some(mut client) = client {
        if let Some(request) = session.restore_step() {
            let req = client.submit(request);
            session.attach_restore(req);
        }
        if let Some(request) = session.copy_step(&document.0, view) {
            let req = client.submit(request);
            session.attach_copy(req);
        }
        for request in session.take_followups() {
            client.submit(request);
        }
    }
    if let Some(bytes) = session.take_memory_export(&document.0, view) {
        ready.0 = Some(ExportReady { file_name: export_file_name(session.name()), bytes });
    }
}

/// Envía el `rename` que el encabezado dejó decidido. Corre en cualquier pantalla:
/// una petición ya decidida no debe quedarse sin enviar si el usuario sale.
pub fn project_rename_driver(
    mut session: ResMut<ProjectSessionRes>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    let Some(mut client) = client else { return };
    if let Some(request) = session.take_rename_request() {
        let req = client.submit(request);
        session.attach_rename(req);
    }
}

/// Autoguardado por proyecto: cada [`AUTOSAVE_PERIOD_SECS`], si el documento
/// cambió, lo escribe en SU proyecto. Sin proyecto del almacén no hace nada.
pub fn project_autosave_tick(
    time: Res<Time>,
    document: Res<EditorDocumentRes>,
    view: Res<EditorViewRes>,
    mut session: ResMut<ProjectSessionRes>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    let Some(mut client) = client else { return };
    if let Some(request) = session.tick(time.delta_secs(), &document.0, view_prefs(&view)) {
        let req = client.submit(request);
        session.attach(req);
    }
}

/// Aplica a la sesión las respuestas del almacén. Corre en CUALQUIER pantalla,
/// como `poll_store_replies`: una respuesta tardía no debe perderse.
pub fn project_session_replies(
    mut messages: MessageReader<StoreReplyMsg>,
    mut session: ResMut<ProjectSessionRes>,
) {
    for message in messages.read() {
        session.on_reply(&message.0);
    }
}

/// La despedida del proyecto: guarda, libera y vuelve a la lista (o cierra).
/// Corre en CUALQUIER pantalla: el cierre de ventana puede llegar en las dos y,
/// sin despedida en curso, no hace nada.
#[allow(clippy::too_many_arguments)]
pub fn project_leave_driver(
    time: Res<Time>,
    document: Res<EditorDocumentRes>,
    view: Res<EditorViewRes>,
    mut session: ResMut<ProjectSessionRes>,
    mut client: Option<NonSendMut<StoreClientRes>>,
    screen: Option<ResMut<AppScreenRes>>,
    projects: Option<ResMut<crate::projects_ui::ProjectsScreenRes>>,
    mut exit: MessageWriter<AppExit>,
    mut update: MessageWriter<ExitForUpdate>,
) {
    if session.leaving().is_none() {
        return;
    }
    // Antes de despedirse (la despedida vacía la sesión): ¿era la que edita?
    let editing = session.writable();
    match session.leave_step(time.delta_secs(), &document.0, view_prefs(&view)) {
        LeaveStep::Wait => {}
        LeaveStep::Submit(request) => {
            if let Some(client) = &mut client {
                let req = client.submit(request);
                session.attach(req);
            }
        }
        LeaveStep::Finish { id, then } => {
            // El proyecto queda libre y deja de ser el «activo» para «Reanudar».
            if let Some(client) = &mut client {
                client.submit(StoreRequest::Release { id });
                // Solo quien EDITABA quita el marcador de «Reanudar», y solo si es el suyo:
                // una ventana de solo lectura, o con otro proyecto, no borra el de la otra.
                if editing {
                    client.submit(StoreRequest::ClearSession { id });
                }
            }
            // La sesión ya está vacía: el editor deja de correr YA (T15.0), no en el
            // próximo fotograma ni cuando B se abra; así no hay hueco en el que una
            // edición no vaya a ningún proyecto. La salida de la aplicación no cambia
            // de pantalla.
            if !then.exits() {
                if let Some(mut screen) = screen {
                    screen.show_projects_now();
                }
            }
            match then {
                AfterLeave::ToProjects => {}
                AfterLeave::Exit => {
                    exit.write(AppExit::Success);
                }
                AfterLeave::ExitForUpdate => {
                    // El aviso va ANTES que la salida y en el mismo fotograma: quien lo lee en
                    // `Last` se compromete con una despedida que ya terminó, nunca antes.
                    update.write(ExitForUpdate);
                    exit.write(AppExit::Success);
                }
                AfterLeave::NewProject => {
                    // El anterior ya está guardado y libre: ahora sí, el nuevo.
                    if let (Some(client), Some(mut projects)) = (&mut client, projects) {
                        projects.begin_create(client);
                    }
                }
            }
        }
    }
}

/// Cierre de la ventana. Con `close_when_requested: false` Bevy ya no cierra
/// solo, así que la salida es cosa nuestra:
///
/// - SIN proyecto del almacén (el arranque actual): sale al instante, igual que
///   antes de existir este sistema;
/// - CON proyecto: se despide (guardar, liberar) y sale al confirmarse o, como
///   mucho, a los [`EXIT_WAIT_SECS`] si el almacén no contesta.
pub fn handle_close_requested(
    mut requests: MessageReader<WindowCloseRequested>,
    mut session: ResMut<ProjectSessionRes>,
    mut exit: MessageWriter<AppExit>,
) {
    if requests.read().next().is_none() {
        return;
    }
    // Con proyecto, la despedida (guardar y liberar) acaba en `Exit`; sin él, no hay
    // nada que esperar y se sale ya.
    if !session.begin_leave(AfterLeave::Exit) {
        exit.write(AppExit::Success);
    }
}

/// El plugin de ventana del cliente: el cierre lo gobierna la sesión del
/// proyecto (ver [`handle_close_requested`]), no Bevy.
pub fn window_plugin() -> WindowPlugin {
    WindowPlugin {
        primary_window: Some(Window {
            title: "Origami Patterns — visor 3D".into(),
            // En la web el lienzo sigue a su contenedor; en escritorio no hace nada.
            fit_canvas_to_parent: true,
            ..Default::default()
        }),
        close_when_requested: false,
        ..Default::default()
    }
}

/// ¿Es Alt+Flecha izquierda? («‹ Proyectos»)
pub fn is_back_shortcut(alt_held: bool, left_just_pressed: bool) -> bool {
    alt_held && left_just_pressed
}

/// Alt+← pide volver a la lista de proyectos.
pub fn project_back_shortcut(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut session: ResMut<ProjectSessionRes>,
) {
    let Some(keys) = keys else { return };
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    if is_back_shortcut(alt, keys.just_pressed(KeyCode::ArrowLeft)) {
        session.begin_leave(AfterLeave::ToProjects);
    }
}

/// Cablea la sesión del proyecto en la app.
pub struct ProjectSessionPlugin;

impl Plugin for ProjectSessionPlugin {
    fn build(&self, app: &mut App) {
        use crate::app_screen::ScreenSet;
        app.init_resource::<ProjectSessionRes>()
            .init_resource::<ExportReadyRes>()
            .add_systems(
                Update,
                project_export_driver.after(project_session_replies).in_set(ScreenSet::Editor),
            )
            .add_message::<WindowCloseRequested>()
            .add_message::<ExitForUpdate>()
            .add_systems(Update, project_autosave_tick.in_set(ScreenSet::Editor))
            .add_systems(Update, project_back_shortcut.in_set(ScreenSet::Editor))
            .add_systems(Update, project_rename_driver.before(project_session_replies))
            .add_systems(Update, project_recovery_driver.after(project_session_replies))
            .add_systems(
                bevy_egui::EguiPrimaryContextPass,
                // Bajo la barra superior (menú Archivo + encabezado), no encima.
                recover::project_banner_ui.after(crate::ui::workspace_ui).in_set(ScreenSet::Editor),
            )
            .add_systems(Update, project_session_replies.after(poll_store_replies))
            .add_systems(
                Update,
                handle_close_requested.before(project_leave_driver).after(project_session_replies),
            )
            // La despedida corre DESPUÉS de todo el editor: al terminar deja la sesión
            // vacía y cambia de pantalla, y ningún sistema de edición debe correr
            // todavía en ese fotograma con la sesión vacía (T15.0).
            .add_systems(
                Update,
                project_leave_driver.after(project_session_replies).after(ScreenSet::Editor),
            );
    }
}

mod recover;

#[cfg(test)]
mod tests_recover_e2e;
pub use recover::{copy_name, Banner, BannerAction};

#[cfg(test)]
mod tests_recover;

#[cfg(test)]
mod tests_rename;

#[cfg(test)]
mod tests_dialogo;

#[cfg(test)]
mod tests_ocultar;

#[cfg(test)]
mod tests_actualizar;

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::document::EditorDocument;
    use engine::planar::SegmentAssignment;
    use project_store::{IdSource, RandomIdsForTests};

    fn id() -> ProjectId {
        RandomIdsForTests::new(9).new_id()
    }

    fn fp() -> Fingerprint {
        Fingerprint::of(b"abierto")
    }

    fn with_crease() -> EditorDocument {
        let mut doc = EditorDocument::default();
        doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
        doc
    }

    fn open_session(doc: &EditorDocument) -> ProjectSessionRes {
        ProjectSessionRes::begin(id(), true, fp(), doc.clone(), None)
    }

    #[test]
    fn sin_cambios_no_escribe_aunque_pase_el_periodo() {
        let doc = with_crease();
        let mut s = open_session(&doc);
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS + 1.0, &doc, None), None);
        assert!(!s.has_in_flight());
    }

    #[test]
    fn con_cambios_escribe_a_ese_proyecto_con_la_huella_esperada() {
        let abierto = EditorDocument::default();
        let mut s = open_session(&abierto);
        let editado = with_crease();
        // Antes del periodo, nada.
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS - 0.1, &editado, None), None);
        // Al cumplirse, UN guardado a ESE proyecto, con la huella de apertura.
        let Some(StoreRequest::Save { id: to, document, view, expected, thumb }) =
            s.tick(0.2, &editado, None)
        else {
            panic!("debio pedir un Save")
        };
        assert_eq!(Some(to), s.id());
        assert_eq!(*document, editado);
        assert_eq!(view, None);
        assert_eq!(expected, Some(fp()));
        assert_eq!(
            thumb,
            ThumbPolicy::regenerate(),
            "el primer autoguardado de la sesion regenera la miniatura"
        );
        assert!(s.has_in_flight());
    }

    #[test]
    fn con_uno_en_vuelo_omite_el_segundo() {
        let abierto = EditorDocument::default();
        let mut s = open_session(&abierto);
        let editado = with_crease();
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &editado, None).is_some());
        s.attach(ReqId(7));
        assert_eq!(s.in_flight_req(), Some(ReqId(7)));
        // Pasa otro periodo y el documento sigue cambiando: no se solapa.
        let mut mas = editado.clone();
        mas.add_crease((0.2, 0.8), (0.8, 0.2), SegmentAssignment::Valley).unwrap().unwrap();
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS, &mas, None), None);
    }

    #[test]
    fn solo_lectura_no_guarda() {
        let abierto = EditorDocument::default();
        let mut s = ProjectSessionRes::begin(id(), false, fp(), abierto, None);
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS * 3.0, &with_crease(), None), None);
        assert!(!s.has_in_flight());
    }

    #[test]
    fn sin_proyecto_no_guarda_nunca() {
        let mut s = ProjectSessionRes::default();
        assert!(!s.is_active());
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS * 3.0, &with_crease(), None), None);
    }

    #[test]
    fn un_cambio_solo_de_vista_no_marca_sin_guardar_pero_se_autoguarda_en_silencio() {
        let doc = with_crease();
        let mut s = open_session(&doc);
        let vista = Some(ViewPrefs { center: (0.5, 0.5), half_extent: 0.7 });
        // (a) Solo la vista: la etiqueta sigue en «Guardado»...
        assert!(!s.is_dirty(&doc, vista), "enfocar o mover la camara no es editar");
        assert_eq!(s.indicator(&doc, vista), Some(SaveIndicator::Saved));
        // ...pero la vista SI se autoguarda, respetando el periodo.
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS - 1.0, &doc, vista), None, "sin saltarse el ritmo");
        let Some(StoreRequest::Save { view, .. }) = s.tick(1.0, &doc, vista) else {
            panic!("la vista debe autoguardarse")
        };
        assert_eq!(view, vista);
        s.attach(ReqId(1));
        assert_eq!(s.indicator(&doc, vista), Some(SaveIndicator::Saved), "en silencio");
    }

    #[test]
    fn una_edicion_real_marca_sin_guardar_y_guarda_documento_y_vista() {
        let doc = with_crease();
        let mut s = open_session(&doc);
        let vista = Some(ViewPrefs { center: (0.5, 0.5), half_extent: 0.7 });
        let mut editado = doc.clone();
        editado.add_crease((0.2, 0.8), (0.8, 0.2), SegmentAssignment::Valley).unwrap().unwrap();
        assert!(s.is_dirty(&editado, vista));
        assert_eq!(s.indicator(&editado, vista), Some(SaveIndicator::Unsaved));
        let Some(StoreRequest::Save { view, .. }) = s.tick(AUTOSAVE_PERIOD_SECS, &editado, vista)
        else {
            panic!("la edicion debe guardarse")
        };
        assert_eq!(view, vista);
    }
}

#[cfg(test)]
mod system_tests {
    use super::*;
    use crate::project_store::StoreReply;
    use engine::planar::SegmentAssignment;
    use project_store::block_on::block_on;
    use std::time::Duration;

    /// App sin ventana con el almacén en memoria y UN proyecto ya abierto.
    fn app_with_open_project() -> (App, ProjectId) {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<EditorDocumentRes>()
            .init_resource::<EditorViewRes>()
            .init_resource::<ProjectSessionRes>()
            .insert_non_send_resource(StoreClientRes::inline())
            .add_systems(Update, project_autosave_tick);
        let (id, fingerprint) = {
            let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
            client.submit(StoreRequest::Create { name: Some("Grulla".into()) });
            let Ok(StoreReply::Created(meta)) = client.drain().remove(0).result else {
                panic!("Create")
            };
            let opened = block_on(client.inline_store().unwrap().open(meta.id)).unwrap().unwrap();
            (meta.id, opened.fingerprint)
        };
        *app.world_mut().resource_mut::<ProjectSessionRes>() =
            ProjectSessionRes::begin(id, true, fingerprint, EditorDocument::default(), None);
        (app, id)
    }

    /// Un frame que dura `secs`.
    fn frame(app: &mut App, secs: f32) {
        app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f32(secs));
        app.update();
    }

    fn drain(app: &mut App) -> Vec<crate::project_store::StoreEnvelope> {
        app.world_mut().non_send_resource_mut::<StoreClientRes>().drain()
    }

    #[test]
    fn el_sistema_escribe_en_el_proyecto_de_la_sesion_cuando_hay_cambios() {
        let (mut app, id) = app_with_open_project();
        let mut editado = EditorDocument::default();
        editado.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Valley).unwrap().unwrap();
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = editado.clone();

        frame(&mut app, AUTOSAVE_PERIOD_SECS - 1.0);
        assert!(drain(&mut app).is_empty(), "aun no toca");
        frame(&mut app, 2.0);
        let respuestas = drain(&mut app);
        assert_eq!(respuestas.len(), 1);
        assert!(matches!(respuestas[0].result, Ok(StoreReply::Saved(_))));

        let client = app.world().non_send_resource::<StoreClientRes>();
        let en_disco = block_on(client.inline_store().unwrap().open(id)).unwrap().unwrap();
        assert_eq!(en_disco.file.document, editado, "se guardo en ESE proyecto");
    }

    #[test]
    fn el_sistema_no_pide_nada_al_almacen_si_no_hay_cambios() {
        let (mut app, _) = app_with_open_project();
        frame(&mut app, AUTOSAVE_PERIOD_SECS + 1.0);
        frame(&mut app, AUTOSAVE_PERIOD_SECS + 1.0);
        assert!(drain(&mut app).is_empty());
    }

    #[test]
    fn el_sistema_sin_proyecto_no_toca_el_almacen_aunque_el_documento_tenga_trazos() {
        let (mut app, _) = app_with_open_project();
        *app.world_mut().resource_mut::<ProjectSessionRes>() = ProjectSessionRes::default();
        let mut doc = EditorDocument::default();
        doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Valley).unwrap().unwrap();
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = doc;
        frame(&mut app, AUTOSAVE_PERIOD_SECS + 1.0);
        assert!(drain(&mut app).is_empty());
    }
}

#[cfg(test)]
mod reply_tests {
    use super::*;
    use crate::project_store::StoreReplyMsg;
    use engine::planar::SegmentAssignment;
    use project_store::block_on::block_on;
    use project_store::{Fault, IdSource, Op, RandomIdsForTests, StoreError};
    use std::time::Duration;

    fn pid() -> ProjectId {
        RandomIdsForTests::new(4).new_id()
    }

    fn crease(doc: &mut EditorDocument, a: (f64, f64), b: (f64, f64)) {
        doc.add_crease(a, b, SegmentAssignment::Mountain).unwrap().unwrap();
    }

    /// Una sesion con un guardado ya enviado (id 3) de `editado`.
    fn session_with_save_in_flight() -> (ProjectSessionRes, EditorDocument) {
        let mut s = ProjectSessionRes::begin(
            pid(),
            true,
            Fingerprint::of(b"abierto"),
            EditorDocument::default(),
            None,
        );
        let mut editado = EditorDocument::default();
        crease(&mut editado, (0.1, 0.1), (0.9, 0.9));
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &editado, None).is_some());
        s.attach(ReqId(3));
        (s, editado)
    }

    fn envelope(id: u64, result: Result<StoreReply, StoreError>) -> StoreEnvelope {
        StoreEnvelope { id: ReqId(id), result }
    }

    fn saved(fp: Fingerprint, s: &ProjectSessionRes) -> StoreReply {
        let meta = project_store::ProjectMeta {
            id: s.id().unwrap(),
            name: project_store::ProjectName::parse("X").unwrap(),
            created_at: project_store::UtcMillis(0),
            modified_at: project_store::UtcMillis(0),
            trashed_at: None,
            format_version: 1,
            revision: 1,
        };
        StoreReply::Saved(project_store::Saved { fingerprint: fp, meta, cache_stale: false })
    }

    #[test]
    fn saved_actualiza_la_huella_y_lo_enviado_pasa_a_ser_lo_guardado() {
        let (mut s, editado) = session_with_save_in_flight();
        let nueva = Fingerprint::of(b"guardado");
        let reply = envelope(3, Ok(saved(nueva, &s)));
        assert!(s.on_reply(&reply));
        assert_eq!(s.fingerprint(), Some(nueva));
        assert!(!s.has_in_flight());
        assert_eq!(s.problem(), None);
        assert!(!s.is_dirty(&editado, None), "lo enviado ya esta guardado");
        // Lo dibujado MIENTRAS volaba el guardado sigue pendiente.
        let mut mas = editado.clone();
        crease(&mut mas, (0.2, 0.8), (0.8, 0.2));
        assert!(s.is_dirty(&mas, None));
    }

    /// GARANTIZA (#16): la política pura. Sin miniatura de esta sesión se regenera; después, no
    /// antes de un minuto.
    #[test]
    fn autosave_thumb_regenerates_first_and_then_at_most_once_a_minute() {
        assert_eq!(autosave_thumb(None), ThumbPolicy::regenerate());
        assert_eq!(autosave_thumb(Some(0.0)), ThumbPolicy::Skip);
        assert_eq!(autosave_thumb(Some(THUMB_MIN_AGE_SECS - 0.1)), ThumbPolicy::Skip);
        assert_eq!(autosave_thumb(Some(THUMB_MIN_AGE_SECS)), ThumbPolicy::regenerate());
    }

    /// GARANTIZA (#16): el autoguardado regenera la miniatura en el PRIMER guardado de la
    /// sesión (una pestaña que se cierra sin «‹ Proyectos» ya no deja la miniatura en blanco),
    /// no en el siguiente (20 s) y sí cuando pasa el minuto.
    #[test]
    fn autosave_regenerates_the_thumbnail_first_then_skips_then_after_a_minute() {
        let mut s = ProjectSessionRes::begin(
            pid(),
            true,
            Fingerprint::of(b"abierto"),
            EditorDocument::default(),
            None,
        );
        let mut doc = EditorDocument::default();
        let round = |s: &mut ProjectSessionRes,
                     doc: &mut EditorDocument,
                     dt: f32,
                     n: u64,
                     from: (f64, f64)| {
            crease(doc, from, (0.9, 0.9));
            let Some(StoreRequest::Save { thumb, .. }) = s.tick(dt, doc, None) else {
                panic!("debio guardar (ronda {n})")
            };
            s.attach(ReqId(n));
            assert!(s.on_reply(&envelope(n, Ok(saved(Fingerprint::of(&[n as u8]), s)))));
            thumb
        };
        let first = round(&mut s, &mut doc, AUTOSAVE_PERIOD_SECS, 3, (0.1, 0.1));
        assert_eq!(first, ThumbPolicy::regenerate(), "el primer autoguardado regenera");
        let second = round(&mut s, &mut doc, AUTOSAVE_PERIOD_SECS, 4, (0.1, 0.2));
        assert_eq!(second, ThumbPolicy::Skip, "20 s despues: sin miniatura");
        let third = round(&mut s, &mut doc, 40.0, 5, (0.1, 0.3));
        assert_eq!(third, ThumbPolicy::regenerate(), "pasado el minuto: otra vez");
    }

    #[test]
    fn una_respuesta_ajena_se_ignora() {
        let (mut s, editado) = session_with_save_in_flight();
        let ajena = envelope(99, Ok(saved(Fingerprint::of(b"otra"), &s)));
        assert!(!s.on_reply(&ajena));
        assert!(!s.on_reply(&envelope(ReqId::BACKGROUND.0, Ok(StoreReply::Released))));
        assert!(s.has_in_flight());
        assert!(s.is_dirty(&editado, None));
        assert_eq!(s.fingerprint(), Some(Fingerprint::of(b"abierto")));
    }

    #[test]
    fn conflicto_deja_el_aviso_no_reintenta_y_conserva_el_documento() {
        let (mut s, editado) = session_with_save_in_flight();
        let otra = Fingerprint::of(b"otra ventana");
        assert!(s.on_reply(&envelope(3, Err(StoreError::Conflict { current: otra }))));
        assert_eq!(s.problem(), Some(&SaveProblem::Conflict { current: otra }));
        assert!(!s.has_in_flight());
        assert!(s.is_dirty(&editado, None), "el documento sigue sin guardar, en memoria");
        // Reintentar a ciegas pisaria a la otra ventana: no se hace.
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS * 5.0, &editado, None), None);
    }

    #[test]
    fn papelera_deja_el_aviso_y_no_reintenta() {
        let (mut s, editado) = session_with_save_in_flight();
        assert!(s.on_reply(&envelope(3, Err(StoreError::InTrash))));
        assert_eq!(s.problem(), Some(&SaveProblem::InTrash));
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS * 5.0, &editado, None), None);
    }

    #[test]
    fn un_fallo_de_disco_es_error_y_se_reintenta_en_el_siguiente_periodo() {
        for fallo in [StoreError::Io("disco".into()), StoreError::QuotaExceeded] {
            let (mut s, editado) = session_with_save_in_flight();
            assert!(s.on_reply(&envelope(3, Err(fallo.clone()))));
            assert_eq!(s.problem(), Some(&SaveProblem::Failed(fallo.to_string())));
            assert!(!s.has_in_flight());
            assert!(s.is_dirty(&editado, None));
            assert!(
                matches!(
                    s.tick(AUTOSAVE_PERIOD_SECS, &editado, None),
                    Some(StoreRequest::Save { .. })
                ),
                "un fallo transitorio se reintenta"
            );
        }
    }

    #[test]
    fn un_guardado_correcto_borra_el_error_anterior() {
        let (mut s, editado) = session_with_save_in_flight();
        s.on_reply(&envelope(3, Err(StoreError::Io("x".into()))));
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &editado, None).is_some());
        s.attach(ReqId(4));
        let ok = saved(Fingerprint::of(b"ok"), &s);
        s.on_reply(&envelope(4, Ok(ok)));
        assert_eq!(s.problem(), None);
    }

    #[test]
    fn sobrescribir_tras_un_conflicto_guarda_sin_huella_esperada() {
        let (mut s, editado) = session_with_save_in_flight();
        s.on_reply(&envelope(
            3,
            Err(StoreError::Conflict { current: Fingerprint::of(b"otra ventana") }),
        ));
        let Some(StoreRequest::Save { expected, thumb, .. }) = s.overwrite(&editado, None) else {
            panic!("debio pedir un Save")
        };
        assert_eq!(expected, None, "sobrescribir = sin huella esperada");
        assert_eq!(thumb, ThumbPolicy::Skip);
        assert_eq!(s.problem(), None);
        assert!(s.has_in_flight());
    }

    // ---- De extremo a extremo, con MemVfs y fallos inyectados ----

    fn app_with_project() -> (App, ProjectId) {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<EditorDocumentRes>()
            .init_resource::<EditorViewRes>()
            .add_message::<StoreReplyMsg>()
            .insert_non_send_resource(StoreClientRes::inline())
            .add_systems(Update, poll_store_replies)
            .add_plugins(ProjectSessionPlugin);
        let (id, fingerprint) = {
            let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
            client.submit(StoreRequest::Create { name: Some("Grulla".into()) });
            let Ok(StoreReply::Created(meta)) = client.drain().remove(0).result else {
                panic!("Create")
            };
            let opened = block_on(client.inline_store().unwrap().open(meta.id)).unwrap().unwrap();
            (meta.id, opened.fingerprint)
        };
        *app.world_mut().resource_mut::<ProjectSessionRes>() =
            ProjectSessionRes::begin(id, true, fingerprint, EditorDocument::default(), None);
        (app, id)
    }

    fn frame(app: &mut App, secs: f32) {
        app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f32(secs));
        app.update();
    }

    /// Dibuja algo en el editor (el documento de la ECS).
    fn draw(app: &mut App) -> EditorDocument {
        let mut doc = EditorDocument::default();
        crease(&mut doc, (0.1, 0.1), (0.9, 0.9));
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = doc.clone();
        doc
    }

    fn session(app: &App) -> &ProjectSessionRes {
        app.world().resource::<ProjectSessionRes>()
    }

    type MemStore = project_store::DirStore<
        project_store::MemVfs,
        crate::project_store::env::SystemClock,
        crate::project_store::env::UuidIds,
    >;

    fn store_of(app: &App) -> &MemStore {
        app.world().non_send_resource::<StoreClientRes>().inline_store().unwrap()
    }

    /// Un periodo de autoguardado y los frames necesarios para que la
    /// respuesta llegue y se aplique.
    fn autosave_round(app: &mut App) {
        frame(app, AUTOSAVE_PERIOD_SECS + 1.0);
        frame(app, 0.0);
    }

    #[test]
    fn de_extremo_a_extremo_el_guardado_correcto_actualiza_la_huella() {
        let (mut app, id) = app_with_project();
        let antes = session(&app).fingerprint();
        let doc = draw(&mut app);
        autosave_round(&mut app);
        assert!(!session(&app).has_in_flight(), "la respuesta debio aplicarse");
        assert_eq!(session(&app).problem(), None);
        assert_ne!(session(&app).fingerprint(), antes);
        assert!(!session(&app).is_dirty(&doc, None));
        let en_disco = block_on(store_of(&app).open(id)).unwrap().unwrap();
        assert_eq!(Some(en_disco.fingerprint), session(&app).fingerprint());
    }

    #[test]
    fn de_extremo_a_extremo_un_disco_lleno_da_error_y_el_documento_sigue_en_memoria() {
        let (mut app, id) = app_with_project();
        let doc = draw(&mut app);
        store_of(&app).vfs().inject(Op::Write, "project.origami", Fault::Quota, None);
        autosave_round(&mut app);
        assert_eq!(
            session(&app).problem(),
            Some(&SaveProblem::Failed(StoreError::QuotaExceeded.to_string()))
        );
        assert_eq!(app.world().resource::<EditorDocumentRes>().0, doc, "documento intacto");
        // Se libera espacio: el siguiente periodo lo guarda solo.
        store_of(&app).vfs().clear_faults();
        autosave_round(&mut app);
        assert_eq!(session(&app).problem(), None);
        let en_disco = block_on(store_of(&app).open(id)).unwrap().unwrap();
        assert_eq!(en_disco.file.document, doc);
    }

    #[test]
    fn de_extremo_a_extremo_otra_ventana_que_guardo_antes_da_conflicto_sin_pisarla() {
        let (mut app, id) = app_with_project();
        draw(&mut app);
        // Otra ventana guarda su version antes que nosotros.
        let mut ajeno = EditorDocument::default();
        crease(&mut ajeno, (0.3, 0.3), (0.7, 0.7));
        block_on(store_of(&app).save(id, &ajeno, None, None, ThumbPolicy::Skip)).unwrap().unwrap();
        autosave_round(&mut app);
        assert!(matches!(session(&app).problem(), Some(SaveProblem::Conflict { .. })));
        let en_disco = block_on(store_of(&app).open(id)).unwrap().unwrap();
        assert_eq!(en_disco.file.document, ajeno, "NO se piso lo de la otra ventana");
    }

    #[test]
    fn de_extremo_a_extremo_un_proyecto_en_la_papelera_avisa_sin_guardar() {
        let (mut app, id) = app_with_project();
        draw(&mut app);
        block_on(store_of(&app).trash(id)).unwrap().unwrap();
        autosave_round(&mut app);
        assert_eq!(session(&app).problem(), Some(&SaveProblem::InTrash));
    }
}

#[cfg(test)]
mod leave_tests {
    use super::*;
    use crate::app_screen::{AppScreen, AppScreenPlugin};
    use engine::planar::SegmentAssignment;
    use project_store::block_on::block_on;
    use project_store::{Fault, IdSource, Op, RandomIdsForTests};
    use std::time::Duration;

    fn pid() -> ProjectId {
        RandomIdsForTests::new(6).new_id()
    }

    fn fp() -> Fingerprint {
        Fingerprint::of(b"abierto")
    }

    fn editado() -> EditorDocument {
        let mut doc = EditorDocument::default();
        doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
        doc
    }

    fn envelope(id: u64, result: Result<StoreReply, StoreError>) -> StoreEnvelope {
        StoreEnvelope { id: ReqId(id), result }
    }

    fn saved_reply(s: &ProjectSessionRes, fp: Fingerprint) -> Result<StoreReply, StoreError> {
        let meta = project_store::ProjectMeta {
            id: s.id().unwrap(),
            name: project_store::ProjectName::parse("X").unwrap(),
            created_at: project_store::UtcMillis(0),
            modified_at: project_store::UtcMillis(0),
            trashed_at: None,
            format_version: 1,
            revision: 1,
        };
        Ok(StoreReply::Saved(project_store::Saved { fingerprint: fp, meta, cache_stale: false }))
    }

    /// Una sesion abierta sobre el documento vacio.
    pub(super) fn session() -> ProjectSessionRes {
        ProjectSessionRes::begin(pid(), true, fp(), EditorDocument::default(), None)
    }

    /// Pide despedirse y devuelve el guardado de despedida (ya con id 5).
    fn leave_and_submit(s: &mut ProjectSessionRes, doc: &EditorDocument) -> StoreRequest {
        assert!(s.begin_leave(AfterLeave::ToProjects));
        let LeaveStep::Submit(request) = s.leave_step(0.016, doc, None) else {
            panic!("debio enviar el guardado de despedida")
        };
        s.attach(ReqId(5));
        request
    }

    #[test]
    fn sin_proyecto_no_hay_de_que_despedirse() {
        let mut s = ProjectSessionRes::default();
        assert!(!s.begin_leave(AfterLeave::ToProjects));
        assert!(s.leaving().is_none());
    }

    #[test]
    fn volver_guarda_con_miniatura_y_solo_al_confirmarse_termina_y_suelta_la_sesion() {
        let mut s = session();
        let doc = editado();
        let id = s.id().unwrap();
        let StoreRequest::Save { id: to, thumb, expected, .. } = leave_and_submit(&mut s, &doc)
        else {
            panic!("no es un Save")
        };
        assert_eq!(to, id);
        assert_eq!(thumb, ThumbPolicy::regenerate(), "al salir se regenera la miniatura");
        assert_eq!(expected, Some(fp()));
        // Hasta que el almacen confirme, NO se vuelve ni se suelta nada.
        assert_eq!(s.leave_step(0.016, &doc, None), LeaveStep::Wait);
        assert!(s.is_active());
        let ok = saved_reply(&s, Fingerprint::of(b"nuevo"));
        assert!(s.on_reply(&envelope(5, ok)));
        assert_eq!(
            s.leave_step(0.016, &doc, None),
            LeaveStep::Finish { id, then: AfterLeave::ToProjects }
        );
        assert!(!s.is_active(), "la sesion queda vacia: el autosave ya no puede escribir");
        assert!(s.leaving().is_none());
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS * 3.0, &doc, None), None);
    }

    #[test]
    fn volver_sin_cambios_envia_save_con_miniatura() {
        let mut s = session();
        let doc = EditorDocument::default();
        assert!(!s.is_dirty(&doc, None));
        let StoreRequest::Save { thumb, .. } = leave_and_submit(&mut s, &doc) else {
            panic!("no es un Save")
        };
        assert_eq!(thumb, ThumbPolicy::regenerate());
    }

    #[test]
    fn un_proyecto_de_solo_lectura_vuelve_sin_guardar() {
        let mut s = ProjectSessionRes::begin(pid(), false, fp(), EditorDocument::default(), None);
        let id = s.id().unwrap();
        s.begin_leave(AfterLeave::ToProjects);
        assert_eq!(
            s.leave_step(0.016, &editado(), None),
            LeaveStep::Finish { id, then: AfterLeave::ToProjects }
        );
    }

    #[test]
    fn si_el_guardado_falla_se_queda_con_aviso_y_la_sesion_intacta() {
        let mut s = session();
        let doc = editado();
        leave_and_submit(&mut s, &doc);
        assert!(s.on_reply(&envelope(5, Err(StoreError::QuotaExceeded))));
        assert_eq!(s.leave_step(0.016, &doc, None), LeaveStep::Wait);
        assert!(s.is_active(), "NO se suelta el proyecto si no se pudo guardar");
        let leaving = s.leaving().unwrap();
        assert_eq!(leaving.failed(), Some(StoreError::QuotaExceeded.to_string().as_str()));
        assert!(s.is_dirty(&doc, None), "el documento sigue en memoria");
    }

    #[test]
    fn volver_sin_guardar_exige_confirmacion() {
        let mut s = session();
        let doc = editado();
        let id = s.id().unwrap();
        leave_and_submit(&mut s, &doc);
        s.on_reply(&envelope(5, Err(StoreError::Io("disco".into()))));
        // Confirmar sin haber preguntado no vale.
        s.confirm_discard();
        assert_eq!(s.leave_step(0.016, &doc, None), LeaveStep::Wait);
        // Preguntar tampoco descarta todavia.
        s.ask_discard();
        assert!(s.leaving().unwrap().confirming_discard());
        assert_eq!(s.leave_step(0.016, &doc, None), LeaveStep::Wait);
        // Cancelar la pregunta devuelve al aviso.
        s.cancel_discard();
        s.confirm_discard();
        assert_eq!(s.leave_step(0.016, &doc, None), LeaveStep::Wait);
        // Preguntar y confirmar: se vuelve sin guardar.
        s.ask_discard();
        s.confirm_discard();
        assert_eq!(
            s.leave_step(0.016, &doc, None),
            LeaveStep::Finish { id, then: AfterLeave::ToProjects }
        );
        assert!(!s.is_active());
    }

    #[test]
    fn no_se_puede_descartar_si_no_ha_fallado_el_guardado() {
        let mut s = session();
        let doc = editado();
        leave_and_submit(&mut s, &doc);
        s.ask_discard();
        s.confirm_discard();
        assert_eq!(s.leave_step(0.016, &doc, None), LeaveStep::Wait, "el guardado sigue en vuelo");
        assert!(s.is_active());
    }

    #[test]
    fn reintentar_vuelve_a_guardar_y_sobrescribir_lo_hace_sin_huella() {
        let mut s = session();
        let doc = editado();
        leave_and_submit(&mut s, &doc);
        s.on_reply(&envelope(
            5,
            Err(StoreError::Conflict { current: Fingerprint::of(b"otra ventana") }),
        ));
        assert!(s.leaving().unwrap().failed().is_some());
        s.retry_leave(true);
        let LeaveStep::Submit(StoreRequest::Save { expected, thumb, .. }) =
            s.leave_step(0.016, &doc, None)
        else {
            panic!("debio reintentar el guardado")
        };
        assert_eq!(expected, None, "sobrescribir = sin huella esperada");
        assert_eq!(thumb, ThumbPolicy::regenerate());
        s.attach(ReqId(6));
        let ok = saved_reply(&s, Fingerprint::of(b"ok"));
        s.on_reply(&envelope(6, ok));
        assert!(matches!(s.leave_step(0.016, &doc, None), LeaveStep::Finish { .. }));
    }

    #[test]
    fn lo_dibujado_durante_el_guardado_de_despedida_se_guarda_antes_de_soltar() {
        let mut s = session();
        let doc = editado();
        leave_and_submit(&mut s, &doc);
        let mut mas = doc.clone();
        mas.add_crease((0.2, 0.8), (0.8, 0.2), SegmentAssignment::Valley).unwrap().unwrap();
        let ok = saved_reply(&s, Fingerprint::of(b"uno"));
        s.on_reply(&envelope(5, ok));
        // Hay cambios nuevos: no se suelta, se vuelve a guardar.
        let LeaveStep::Submit(StoreRequest::Save { document, .. }) =
            s.leave_step(0.016, &mas, None)
        else {
            panic!("debio guardar otra vez")
        };
        assert_eq!(*document, mas);
        assert!(s.is_active());
    }

    #[test]
    fn con_un_autoguardado_en_vuelo_espera_su_respuesta_antes_de_guardar() {
        let mut s = ProjectSessionRes::begin(pid(), true, fp(), EditorDocument::default(), None);
        let doc = editado();
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &doc, None).is_some());
        s.attach(ReqId(3));
        s.begin_leave(AfterLeave::ToProjects);
        assert_eq!(s.leave_step(0.016, &doc, None), LeaveStep::Wait, "no se solapan dos Save");
        let ok = saved_reply(&s, Fingerprint::of(b"auto"));
        s.on_reply(&envelope(3, ok));
        // Ya con la huella nueva, el guardado de despedida (miniatura) la usa.
        let LeaveStep::Submit(StoreRequest::Save { expected, .. }) =
            s.leave_step(0.016, &doc, None)
        else {
            panic!("debio guardar")
        };
        assert_eq!(expected, Some(Fingerprint::of(b"auto")));
    }

    #[test]
    fn mientras_se_despide_el_autoguardado_calla() {
        let mut s = session();
        s.begin_leave(AfterLeave::ToProjects);
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS * 3.0, &editado(), None), None);
    }

    #[test]
    fn seguir_editando_cancela_una_despedida_fallida_pero_no_una_en_curso() {
        let mut s = session();
        let doc = editado();
        leave_and_submit(&mut s, &doc);
        s.cancel_leave();
        assert!(s.leaving().is_some(), "en curso, sin fallo: no se cancela");
        s.on_reply(&envelope(5, Err(StoreError::Io("x".into()))));
        s.cancel_leave();
        assert!(s.leaving().is_none());
        assert!(s.is_active());
    }

    /// T14.0b: «Volver» no espera para siempre a un almacén colgado. Pasado el
    /// tope NO cambia de pantalla ni descarta nada: enseña el mismo aviso que un
    /// guardado fallido (Reintentar / Seguir editando / Volver sin guardar).
    #[test]
    fn volver_con_el_almacen_colgado_avisa_al_tope_sin_soltar_ni_descartar() {
        let mut s = session();
        let doc = editado();
        leave_and_submit(&mut s, &doc);
        // Casi en el tope: sigue esperando, sin aviso.
        assert_eq!(s.leave_step(BACK_WAIT_SECS - 0.5, &doc, None), LeaveStep::Wait);
        assert!(s.leaving().unwrap().failed().is_none());
        // Se cumple el tope: aviso, y NADA se suelta ni se descarta.
        assert_eq!(s.leave_step(0.5, &doc, None), LeaveStep::Wait);
        let leaving = s.leaving().unwrap();
        assert!(leaving.failed().is_some_and(|t| t.contains("no responde")), "{leaving:?}");
        assert!(s.is_active() && s.is_dirty(&doc, None), "el documento y la sesión siguen");
        // Mismos botones que un guardado fallido.
        assert_eq!(
            s.header_actions(),
            vec![HeaderAction::RetryLeave, HeaderAction::KeepEditing, HeaderAction::AskDiscard]
        );
        // Y descartar sigue exigiendo confirmación.
        s.confirm_discard();
        assert_eq!(s.leave_step(0.016, &doc, None), LeaveStep::Wait);
        s.ask_discard();
        s.confirm_discard();
        assert!(matches!(s.leave_step(0.016, &doc, None), LeaveStep::Finish { .. }));
    }

    #[test]
    fn tras_el_tope_seguir_editando_cancela_y_reintentar_vuelve_a_esperar() {
        let mut s = session();
        let doc = editado();
        leave_and_submit(&mut s, &doc);
        s.leave_step(BACK_WAIT_SECS, &doc, None);
        assert!(s.leaving().unwrap().failed().is_some());
        s.retry_leave(false);
        assert!(s.leaving().unwrap().failed().is_none());
        // El guardado viejo sigue en vuelo: se espera otro tope completo.
        assert_eq!(s.leave_step(BACK_WAIT_SECS - 0.5, &doc, None), LeaveStep::Wait);
        assert!(s.leaving().unwrap().failed().is_none());
        s.leave_step(0.5, &doc, None);
        assert!(s.leaving().unwrap().failed().is_some());
        s.cancel_leave();
        assert!(s.leaving().is_none() && s.is_active());
    }

    #[test]
    fn si_la_respuesta_llega_tarde_y_es_buena_la_despedida_termina() {
        let mut s = session();
        let doc = editado();
        let id = s.id().unwrap();
        leave_and_submit(&mut s, &doc);
        s.leave_step(BACK_WAIT_SECS, &doc, None);
        assert!(s.leaving().unwrap().failed().is_some());
        let ok = saved_reply(&s, Fingerprint::of(b"tarde"));
        assert!(s.on_reply(&envelope(5, ok)));
        assert!(s.leaving().unwrap().failed().is_none(), "el aviso de espera ya no procede");
        assert_eq!(
            s.leave_step(0.016, &doc, None),
            LeaveStep::Finish { id, then: AfterLeave::ToProjects }
        );
    }

    #[test]
    fn el_tope_de_cerrar_es_el_suyo_y_con_trabajo_sin_guardar_avisa_en_vez_de_salir() {
        // Salir tiene su propio tope (2 s, no 5): pasado, AVISA y se queda (W1).
        let mut s = session();
        let doc = editado();
        s.begin_leave(AfterLeave::Exit);
        let LeaveStep::Submit(_) = s.leave_step(0.016, &doc, None) else { panic!("Save") };
        s.attach(ReqId(5));
        assert_eq!(s.leave_step(EXIT_WAIT_SECS, &doc, None), LeaveStep::Wait);
        assert!(s.leaving().unwrap().failed().is_some());
        assert_eq!(s.leave_step(100.0, &doc, None), LeaveStep::Wait, "no sale solo jamas");
    }

    #[test]
    fn con_el_documento_limpio_el_tope_de_cerrar_si_deja_salir() {
        let mut s = session();
        let id = s.id().unwrap();
        let limpio = EditorDocument::default();
        s.begin_leave(AfterLeave::Exit);
        let LeaveStep::Submit(_) = s.leave_step(0.016, &limpio, None) else { panic!("Save") };
        s.attach(ReqId(5));
        assert_eq!(
            s.leave_step(EXIT_WAIT_SECS, &limpio, None),
            LeaveStep::Finish { id, then: AfterLeave::Exit }
        );
    }

    #[test]
    fn los_textos_de_descartar_dependen_de_si_se_vuelve_o_se_sale() {
        let mut s = session();
        s.begin_leave(AfterLeave::ToProjects);
        assert_eq!(s.action_label(HeaderAction::AskDiscard), "Volver sin guardar");
        assert_eq!(s.action_label(HeaderAction::ConfirmDiscard), "Sí, descartar los cambios");
        s.begin_leave(AfterLeave::Exit);
        assert_eq!(s.action_label(HeaderAction::AskDiscard), "Salir sin guardar");
        assert_eq!(s.action_label(HeaderAction::ConfirmDiscard), "Sí, salir sin guardar");
        assert_eq!(s.action_label(HeaderAction::RetryLeave), "Reintentar");
    }

    #[test]
    fn al_pedir_confirmacion_el_foco_pide_la_opcion_segura_una_sola_vez() {
        let mut s = session();
        let doc = editado();
        s.begin_leave(AfterLeave::Exit);
        let LeaveStep::Submit(_) = s.leave_step(0.016, &doc, None) else { panic!("Save") };
        s.attach(ReqId(5));
        s.leave_step(EXIT_WAIT_SECS, &doc, None);
        assert!(!s.take_focus_cancel(), "sin confirmacion no hay foco que dar");
        s.apply(HeaderAction::AskDiscard);
        assert!(s.take_focus_cancel());
        assert!(!s.take_focus_cancel(), "una sola vez");
    }

    #[test]
    fn el_atajo_de_volver_es_alt_flecha_izquierda() {
        assert!(is_back_shortcut(true, true));
        assert!(!is_back_shortcut(false, true));
        assert!(!is_back_shortcut(true, false));
    }

    // ---- De extremo a extremo ----

    fn app_with_project() -> (App, ProjectId) {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<EditorDocumentRes>()
            .init_resource::<EditorViewRes>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_non_send_resource(StoreClientRes::inline())
            .add_plugins((AppScreenPlugin, ProjectSessionPlugin));
        let (id, fingerprint) = {
            let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
            client.submit(StoreRequest::Create { name: Some("Grulla".into()) });
            let Ok(StoreReply::Created(meta)) = client.drain().remove(0).result else {
                panic!("Create")
            };
            client.submit(StoreRequest::SetSession { active: Some(meta.id) });
            client.drain();
            let opened = block_on(client.inline_store().unwrap().open(meta.id)).unwrap().unwrap();
            (meta.id, opened.fingerprint)
        };
        *app.world_mut().resource_mut::<ProjectSessionRes>() =
            ProjectSessionRes::begin(id, true, fingerprint, EditorDocument::default(), None);
        (app, id)
    }

    fn frame(app: &mut App, secs: f32) {
        app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f32(secs));
        app.update();
    }

    fn store_of(
        app: &App,
    ) -> &project_store::DirStore<
        project_store::MemVfs,
        crate::project_store::env::SystemClock,
        crate::project_store::env::UuidIds,
    > {
        app.world().non_send_resource::<StoreClientRes>().inline_store().unwrap()
    }

    fn screen(app: &App) -> AppScreen {
        app.world().resource::<AppScreenRes>().screen()
    }

    fn draw(app: &mut App) -> EditorDocument {
        let doc = editado();
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = doc.clone();
        doc
    }

    #[test]
    fn de_extremo_a_extremo_volver_guarda_libera_borra_la_sesion_activa_y_cambia_de_pantalla() {
        let (mut app, id) = app_with_project();
        let doc = draw(&mut app);
        app.world_mut().resource_mut::<ProjectSessionRes>().begin_leave(AfterLeave::ToProjects);
        for _ in 0..6 {
            frame(&mut app, 0.016);
        }
        assert_eq!(screen(&app), AppScreen::Projects);
        assert!(!app.world().resource::<ProjectSessionRes>().is_active());
        let en_disco = block_on(store_of(&app).open(id)).unwrap().unwrap();
        assert_eq!(en_disco.file.document, doc, "se guardo antes de volver");
        assert!(
            block_on(store_of(&app).thumbnail(id)).unwrap().unwrap().is_some(),
            "y se regenero la miniatura"
        );
        assert_eq!(
            block_on(store_of(&app).session()).unwrap().active,
            None,
            "ya no hay que reanudarlo"
        );
        // Volver NO limpia el documento (quien guarda aun lo necesitaba).
        assert_eq!(app.world().resource::<EditorDocumentRes>().0, doc);
    }

    #[test]
    fn de_extremo_a_extremo_si_el_disco_falla_se_queda_en_el_editor_y_descartar_pide_confirmacion()
    {
        let (mut app, _) = app_with_project();
        let doc = draw(&mut app);
        store_of(&app).vfs().inject(Op::Write, "project.origami", Fault::Quota, None);
        app.world_mut().resource_mut::<ProjectSessionRes>().begin_leave(AfterLeave::ToProjects);
        for _ in 0..6 {
            frame(&mut app, 0.016);
        }
        assert!(matches!(screen(&app), AppScreen::Editor(None)), "se queda en el editor");
        {
            let session = app.world().resource::<ProjectSessionRes>();
            assert!(session.is_active());
            assert!(session.leaving().unwrap().failed().is_some());
        }
        assert_eq!(app.world().resource::<EditorDocumentRes>().0, doc);
        // «Volver sin guardar»: primero pregunta, luego vuelve.
        app.world_mut().resource_mut::<ProjectSessionRes>().ask_discard();
        frame(&mut app, 0.016);
        assert!(matches!(screen(&app), AppScreen::Editor(None)), "aun no confirmo");
        app.world_mut().resource_mut::<ProjectSessionRes>().confirm_discard();
        for _ in 0..3 {
            frame(&mut app, 0.016);
        }
        assert_eq!(screen(&app), AppScreen::Projects);
        assert!(!app.world().resource::<ProjectSessionRes>().is_active());
    }

    #[test]
    fn de_extremo_a_extremo_alt_flecha_izquierda_empieza_a_despedirse() {
        let (mut app, _) = app_with_project();
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::AltLeft);
            keys.press(KeyCode::ArrowLeft);
        }
        frame(&mut app, 0.016);
        assert!(app.world().resource::<ProjectSessionRes>().leaving().is_some());
    }

    #[test]
    fn de_extremo_a_extremo_alt_flecha_sin_proyecto_no_hace_nada() {
        let (mut app, _) = app_with_project();
        *app.world_mut().resource_mut::<ProjectSessionRes>() = ProjectSessionRes::default();
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::AltLeft);
            keys.press(KeyCode::ArrowLeft);
        }
        frame(&mut app, 0.016);
        assert!(app.world().resource::<ProjectSessionRes>().leaving().is_none());
        assert!(matches!(screen(&app), AppScreen::Editor(None)));
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;
    use engine::planar::SegmentAssignment;
    use project_store::{IdSource, RandomIdsForTests};

    fn pid() -> ProjectId {
        RandomIdsForTests::new(8).new_id()
    }

    fn editado() -> EditorDocument {
        let mut doc = EditorDocument::default();
        doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
        doc
    }

    fn session(writable: bool) -> ProjectSessionRes {
        ProjectSessionRes::begin(
            pid(),
            writable,
            Fingerprint::of(b"abierto"),
            EditorDocument::default(),
            None,
        )
    }

    fn fail(s: &mut ProjectSessionRes, error: StoreError) {
        s.attach(ReqId(1));
        s.on_reply(&StoreEnvelope { id: ReqId(1), result: Err(error) });
    }

    #[test]
    fn sin_proyecto_no_hay_indicador_ni_botones() {
        let s = ProjectSessionRes::default();
        assert_eq!(s.indicator(&editado(), None), None);
        assert!(s.header_actions().is_empty());
    }

    #[test]
    fn guardado_cuando_lo_que_se_ve_es_lo_que_hay_en_disco() {
        let s = session(true);
        assert_eq!(s.indicator(&EditorDocument::default(), None), Some(SaveIndicator::Saved));
    }

    #[test]
    fn sin_guardar_cuando_hay_cambios() {
        let s = session(true);
        assert_eq!(s.indicator(&editado(), None), Some(SaveIndicator::Unsaved));
        // Un cambio solo de vista (enfocar un fallo, mover la camara) NO es una edicion.
        let vista = Some(ViewPrefs { center: (0.5, 0.5), half_extent: 0.9 });
        assert_eq!(s.indicator(&EditorDocument::default(), vista), Some(SaveIndicator::Saved));
    }

    #[test]
    fn guardando_mientras_hay_un_guardado_en_vuelo() {
        let mut s = session(true);
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &editado(), None).is_some());
        assert_eq!(s.indicator(&editado(), None), Some(SaveIndicator::Saving));
    }

    #[test]
    fn solo_lectura_manda_sobre_todo_lo_demas() {
        let s = session(false);
        assert_eq!(s.indicator(&editado(), None), Some(SaveIndicator::ReadOnly));
    }

    #[test]
    fn error_por_conflicto_papelera_o_disco_y_manda_sobre_sin_guardar() {
        for error in [
            StoreError::Conflict { current: Fingerprint::of(b"otra") },
            StoreError::InTrash,
            StoreError::QuotaExceeded,
            StoreError::Io("disco".into()),
        ] {
            let mut s = session(true);
            assert!(s.tick(AUTOSAVE_PERIOD_SECS, &editado(), None).is_some());
            fail(&mut s, error);
            assert_eq!(s.indicator(&editado(), None), Some(SaveIndicator::Error));
            assert!(s.problem_text().is_some());
        }
    }

    #[test]
    fn un_reintento_tras_un_error_dice_guardando_y_si_vuelve_a_fallar_error() {
        let mut s = session(true);
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &editado(), None).is_some());
        fail(&mut s, StoreError::Io("disco".into()));
        assert_eq!(s.indicator(&editado(), None), Some(SaveIndicator::Error));
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &editado(), None).is_some());
        assert_eq!(s.indicator(&editado(), None), Some(SaveIndicator::Saving));
        fail(&mut s, StoreError::Io("disco".into()));
        assert_eq!(s.indicator(&editado(), None), Some(SaveIndicator::Error));
    }

    #[test]
    fn las_etiquetas_son_las_del_encabezado() {
        assert_eq!(SaveIndicator::Saved.label(), "Guardado");
        assert_eq!(SaveIndicator::Saving.label(), "Guardando…");
        assert_eq!(SaveIndicator::Unsaved.label(), "Sin guardar");
        assert_eq!(SaveIndicator::ReadOnly.label(), "Solo lectura");
        assert_eq!(SaveIndicator::Error.label(), "Error");
        assert_eq!(HeaderAction::Back.label(), "‹ Proyectos");
    }

    #[test]
    fn con_proyecto_el_boton_es_volver_y_con_conflicto_sigue_siendo_solo_volver() {
        let mut s = session(true);
        assert_eq!(s.header_actions(), vec![HeaderAction::Back]);
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &editado(), None).is_some());
        fail(&mut s, StoreError::Conflict { current: Fingerprint::of(b"otra") });
        assert_eq!(s.header_actions(), vec![HeaderAction::Back], "Sobrescribir vive en el banner");
    }

    #[test]
    fn pulsar_volver_empieza_la_despedida_y_los_botones_se_apartan() {
        let mut s = session(true);
        s.apply(HeaderAction::Back);
        assert_eq!(s.leaving().map(Leaving::then), Some(AfterLeave::ToProjects));
        assert!(s.header_actions().is_empty(), "guardando: nada que pulsar");
    }

    #[test]
    fn tras_fallar_la_despedida_se_ofrece_reintentar_seguir_o_volver_sin_guardar() {
        let mut s = session(true);
        s.apply(HeaderAction::Back);
        let LeaveStep::Submit(_) = s.leave_step(0.0, &editado(), None) else { panic!("Save") };
        fail(&mut s, StoreError::Io("disco".into()));
        assert_eq!(
            s.header_actions(),
            vec![HeaderAction::RetryLeave, HeaderAction::KeepEditing, HeaderAction::AskDiscard]
        );
        // «Volver sin guardar» pide confirmacion: solo quedan confirmar/cancelar.
        s.apply(HeaderAction::AskDiscard);
        assert_eq!(
            s.header_actions(),
            vec![HeaderAction::ConfirmDiscard, HeaderAction::CancelDiscard]
        );
        s.apply(HeaderAction::CancelDiscard);
        assert_eq!(s.header_actions().len(), 3);
        // Reintentar vuelve a guardar; seguir editando abandona la despedida.
        s.apply(HeaderAction::RetryLeave);
        assert!(matches!(s.leave_step(0.0, &editado(), None), LeaveStep::Submit(_)));
        fail(&mut s, StoreError::Io("disco".into()));
        s.apply(HeaderAction::KeepEditing);
        assert!(s.leaving().is_none());
        assert_eq!(s.header_actions(), vec![HeaderAction::Back]);
    }

    #[test]
    fn un_conflicto_al_despedirse_ofrece_sobrescribir_y_volver() {
        let mut s = session(true);
        s.apply(HeaderAction::Back);
        let LeaveStep::Submit(_) = s.leave_step(0.0, &editado(), None) else { panic!("Save") };
        fail(&mut s, StoreError::Conflict { current: Fingerprint::of(b"otra") });
        assert!(s.header_actions().contains(&HeaderAction::OverwriteLeave));
        s.apply(HeaderAction::OverwriteLeave);
        let LeaveStep::Submit(StoreRequest::Save { expected, .. }) =
            s.leave_step(0.0, &editado(), None)
        else {
            panic!("debio reintentar")
        };
        assert_eq!(expected, None);
    }

    #[test]
    fn sobrescribir_pedido_desde_el_banner_guarda_sin_huella_en_el_siguiente_tick() {
        let mut s = session(true);
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &editado(), None).is_some());
        fail(&mut s, StoreError::Conflict { current: Fingerprint::of(b"otra") });
        s.apply_banner(BannerAction::Overwrite);
        // No hace falta esperar al periodo.
        let Some(StoreRequest::Save { expected, .. }) = s.tick(0.016, &editado(), None) else {
            panic!("debio guardar ya")
        };
        assert_eq!(expected, None);
        assert_eq!(s.problem(), None);
    }

    /// Pinta el nombre del proyecto en un `Context` sin ventana; con `click` pulsa en el centro
    /// del nombre (el rectangulo se mide en un fotograma previo, igual de colocado).
    fn paint_name(ctx: &egui::Context, s: &mut ProjectSessionRes, click: bool) -> egui::Rect {
        fn run(
            ctx: &egui::Context,
            input: egui::RawInput,
            s: &mut ProjectSessionRes,
        ) -> egui::Rect {
            let mut rect = egui::Rect::NOTHING;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        paint_project_name(ui, s);
                        rect = ui.min_rect();
                    });
                });
            });
            rect
        }
        let rect = run(ctx, egui::RawInput::default(), s);
        if click {
            let at = rect.center();
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            // Un fotograma por evento: egui decide el clic con el estado del anterior.
            for event in [egui::Event::PointerMoved(at), button(true), button(false)] {
                run(ctx, egui::RawInput { events: vec![event], ..Default::default() }, s);
            }
        }
        rect
    }

    /// El hueco del indicador mide lo mismo en «Guardado», «Sin guardar» y «Guardando…»: lo que
    /// viene detras en la barra no se desplaza al cambiar de estado.
    #[test]
    fn save_indicator_width_is_equal_in_all_states() {
        let ctx = egui::Context::default();
        let mut widths = Vec::new();
        for state in [SaveIndicator::Saved, SaveIndicator::Unsaved, SaveIndicator::Saving] {
            let mut width = 0.0;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        width = paint_indicator(ui, state, egui::Color32::WHITE).rect.width();
                    });
                });
            });
            widths.push(width);
        }
        assert!(widths[0] > 0.0, "el indicador ocupa sitio");
        assert_eq!(widths[0], widths[1], "Guardado y Sin guardar");
        assert_eq!(widths[1], widths[2], "Sin guardar y Guardando");
        // Y es al menos tan ancho como el texto mas largo.
        let longest = ALL_INDICATORS.iter().map(|i| i.label().chars().count()).max().unwrap();
        assert!(widths[0] >= longest as f32, "cabe el texto mas largo ({longest} letras)");
    }

    /// Un proyecto recien abierto muestra su nombre sin edicion pendiente.
    #[test]
    fn new_project_title_is_not_in_edit_mode() {
        let ctx = egui::Context::default();
        let mut s = session(true);
        paint_name(&ctx, &mut s, false);
        assert!(!s.is_renaming(), "sin clic no hay renombrado");
    }

    /// Un solo clic en el titulo empieza a renombrar (antes pedia doble clic).
    #[test]
    fn click_title_starts_rename() {
        let ctx = egui::Context::default();
        let mut s = session(true);
        paint_name(&ctx, &mut s, true);
        assert!(s.is_renaming(), "un clic basta para renombrar");
    }

    /// En solo lectura el clic no renombra.
    #[test]
    fn click_title_read_only_does_not_rename() {
        let ctx = egui::Context::default();
        let mut s = session(false);
        paint_name(&ctx, &mut s, true);
        assert!(!s.is_renaming());
    }

    /// El pintado de egui no entra en panico en ningun estado.
    #[test]
    fn pintar_el_encabezado_en_cada_estado_no_entra_en_panico() {
        let doc = editado();
        let mut estados = vec![ProjectSessionRes::default(), session(true), session(false)];
        let mut con_error = session(true);
        con_error.tick(AUTOSAVE_PERIOD_SECS, &doc, None);
        fail(&mut con_error, StoreError::Conflict { current: Fingerprint::of(b"otra") });
        estados.push(con_error);
        let mut despidiendose = session(true);
        despidiendose.apply(HeaderAction::Back);
        despidiendose.leave_step(0.0, &doc, None);
        fail(&mut despidiendose, StoreError::Io("x".into()));
        despidiendose.apply(HeaderAction::AskDiscard);
        estados.push(despidiendose);

        let ctx = egui::Context::default();
        for mut estado in estados {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    paint_project_header(ui, &mut estado, &doc, None);
                });
            });
        }
    }
}

#[cfg(test)]
mod close_tests {
    use super::*;
    use crate::project_store::StoreReplyMsg;
    use engine::planar::SegmentAssignment;
    use project_store::block_on::block_on;
    use project_store::{Fault, Op};
    use std::time::Duration;

    fn editado() -> EditorDocument {
        let mut doc = EditorDocument::default();
        doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
        doc
    }

    /// App sin ventana con el plugin de sesion. `con_almacen_vivo` decide si las
    /// respuestas del almacen se recogen (`poll_store_replies`) o no (colgado).
    fn app(con_almacen_vivo: bool) -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Exited>()
            .init_resource::<EditorDocumentRes>()
            .init_resource::<EditorViewRes>()
            .add_message::<StoreReplyMsg>()
            .insert_non_send_resource(StoreClientRes::inline())
            .add_plugins(ProjectSessionPlugin);
        if con_almacen_vivo {
            app.add_systems(Update, poll_store_replies);
        }
        app
    }

    fn open_project(app: &mut App, writable: bool) -> ProjectId {
        let (id, fingerprint) = {
            let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
            client.submit(StoreRequest::Create { name: Some("Grulla".into()) });
            let Ok(StoreReply::Created(meta)) = client.drain().remove(0).result else {
                panic!("Create")
            };
            client.submit(StoreRequest::SetSession { active: Some(meta.id) });
            client.drain();
            let opened = block_on(client.inline_store().unwrap().open(meta.id)).unwrap().unwrap();
            (meta.id, opened.fingerprint)
        };
        *app.world_mut().resource_mut::<ProjectSessionRes>() =
            ProjectSessionRes::begin(id, writable, fingerprint, EditorDocument::default(), None);
        id
    }

    /// Se anota si hubo una peticion de salir: `AppExit` solo vive unos fotogramas.
    #[derive(Resource, Default)]
    struct Exited(bool);

    fn frame(app: &mut App, secs: f32) {
        app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f32(secs));
        app.update();
        if app.should_exit().is_some() {
            app.world_mut().resource_mut::<Exited>().0 = true;
        }
    }

    fn close_window(app: &mut App) {
        let window = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(WindowCloseRequested { window });
    }

    fn exited(app: &App) -> bool {
        app.world().resource::<Exited>().0
    }

    /// L19c: cerrar una ventana de SOLO LECTURA no borra el «Reanudar» de la otra ventana
    /// (que es quien tiene el proyecto abierto para editar).
    #[test]
    fn cerrar_una_ventana_de_solo_lectura_no_borra_el_reanudar_de_la_otra() {
        let mut app = app(true);
        let id = open_project(&mut app, false);
        close_window(&mut app);
        frame(&mut app, 0.016);
        frame(&mut app, 0.016);
        assert!(exited(&app), "sin nada que guardar se sale");
        let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
        client.submit(StoreRequest::Session);
        let Ok(StoreReply::Session(s)) = client.drain().pop().unwrap().result else {
            panic!("Session")
        };
        assert_eq!(s.active, Some(id), "el marcador de la otra ventana sigue");
    }

    /// Y una ventana que edita OTRO proyecto tampoco borra el marcador ajeno.
    #[test]
    fn despedirse_de_un_proyecto_no_borra_el_activo_de_otro() {
        let mut app = app(true);
        let propio = open_project(&mut app, true);
        let ajeno = {
            let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
            client.submit(StoreRequest::Create { name: Some("Ajeno".into()) });
            let Ok(StoreReply::Created(meta)) = client.drain().remove(0).result else {
                panic!("Create")
            };
            client.submit(StoreRequest::SetSession { active: Some(meta.id) });
            client.drain();
            meta.id
        };
        assert_ne!(propio, ajeno);
        close_window(&mut app);
        for _ in 0..4 {
            frame(&mut app, 0.016);
        }
        assert!(exited(&app));
        let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
        client.submit(StoreRequest::Session);
        let Ok(StoreReply::Session(s)) = client.drain().pop().unwrap().result else {
            panic!("Session")
        };
        assert_eq!(s.active, Some(ajeno), "el marcador de la otra ventana sigue");
    }
    #[test]
    fn window_plugin_fits_canvas() {
        let window = window_plugin().primary_window.expect("ventana primaria");
        assert!(window.fit_canvas_to_parent, "el lienzo web debe seguir a su contenedor");
    }

    #[test]
    fn la_ventana_del_cliente_no_se_cierra_sola() {
        let plugin = window_plugin();
        assert!(!plugin.close_when_requested, "el cierre lo gobierna la sesion del proyecto");
        assert!(plugin.primary_window.is_some());
    }

    /// Comportamiento ACTUAL: sin proyecto del almacen, cerrar la ventana sale
    /// al instante, sin esperar nada.
    #[test]
    fn sin_proyecto_cerrar_sale_en_el_mismo_frame() {
        let mut app = app(true);
        frame(&mut app, 0.016);
        assert!(!exited(&app), "no sale solo");
        close_window(&mut app);
        frame(&mut app, 0.016);
        assert!(exited(&app));
    }

    #[test]
    fn con_guardado_pendiente_guarda_y_luego_sale() {
        let mut app = app(true);
        let id = open_project(&mut app, true);
        let doc = editado();
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = doc.clone();
        close_window(&mut app);
        frame(&mut app, 0.016);
        assert!(!exited(&app), "primero hay que esperar a que el almacen confirme el guardado");
        for _ in 0..4 {
            frame(&mut app, 0.016);
        }
        assert!(exited(&app));
        let client = app.world().non_send_resource::<StoreClientRes>();
        let en_disco = block_on(client.inline_store().unwrap().open(id)).unwrap().unwrap();
        assert_eq!(en_disco.file.document, doc, "salio DESPUES de guardar");
        assert_eq!(block_on(client.inline_store().unwrap().session()).unwrap().active, None);
    }

    #[test]
    fn con_el_almacen_colgado_avisa_a_los_dos_segundos_y_no_sale() {
        let mut app = app(false);
        open_project(&mut app, true);
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = editado();
        close_window(&mut app);
        frame(&mut app, 0.016);
        frame(&mut app, 1.0);
        assert!(!exited(&app), "a ~1 s todavia espera");
        assert!(leaving_failed(&app).is_none(), "a ~1 s todavia no avisa");
        frame(&mut app, 0.9);
        assert!(leaving_failed(&app).is_none(), "a ~1.9 s todavia no avisa");
        frame(&mut app, 0.2);
        assert!(leaving_failed(&app).is_some(), "a los 2 s avisa de que el almacen no responde");
        for _ in 0..30 {
            frame(&mut app, 1.0);
        }
        assert!(!exited(&app), "con trabajo sin guardar NUNCA sale solo");
        assert_eq!(app.world().resource::<EditorDocumentRes>().0, editado());
    }

    fn leaving_failed(app: &App) -> Option<String> {
        app.world()
            .resource::<ProjectSessionRes>()
            .leaving()
            .and_then(|l| l.failed().map(str::to_string))
    }

    /// El disco rechaza el guardado (cuota) `times` veces (`None` = siempre).
    fn inject_quota(app: &App, times: Option<usize>) {
        let client = app.world().non_send_resource::<StoreClientRes>();
        client.inline_store().unwrap().vfs().inject(
            Op::Write,
            "project.origami",
            Fault::Quota,
            times,
        );
    }

    /// Cierra la ventana con un documento editado y el disco averiado, y deja
    /// pasar unos fotogramas.
    fn close_with_broken_disk(app: &mut App, times: Option<usize>) {
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = editado();
        inject_quota(app, times);
        close_window(app);
        for _ in 0..8 {
            frame(app, 0.016);
        }
    }

    fn press(app: &mut App, action: HeaderAction) {
        app.world_mut().resource_mut::<ProjectSessionRes>().apply(action);
    }

    /// W1 (INV-3): un guardado fallido al cerrar NO pierde el trabajo: la ventana
    /// se queda abierta, con aviso y con las salidas.
    #[test]
    fn si_el_guardado_falla_al_cerrar_no_sale_y_conserva_el_documento() {
        let mut app = app(true);
        open_project(&mut app, true);
        close_with_broken_disk(&mut app, None);
        assert!(!exited(&app), "no se sale con trabajo sin guardar");
        assert!(leaving_failed(&app).is_some(), "se avisa del fallo");
        assert_eq!(app.world().resource::<EditorDocumentRes>().0, editado());
        let actions = app.world().resource::<ProjectSessionRes>().header_actions();
        for wanted in [
            HeaderAction::RetryLeave,
            HeaderAction::ExportMine,
            HeaderAction::KeepEditing,
            HeaderAction::AskDiscard,
        ] {
            assert!(actions.contains(&wanted), "{wanted:?} en {actions:?}");
        }
    }

    #[test]
    fn un_segundo_clic_en_la_x_no_salta_la_confirmacion() {
        let mut app = app(true);
        open_project(&mut app, true);
        close_with_broken_disk(&mut app, None);
        close_window(&mut app);
        for _ in 0..8 {
            frame(&mut app, 3.0);
        }
        assert!(!exited(&app), "la X otra vez no equivale a descartar");
        press(&mut app, HeaderAction::AskDiscard);
        close_window(&mut app);
        for _ in 0..4 {
            frame(&mut app, 0.016);
        }
        assert!(!exited(&app), "ni siquiera con la confirmacion abierta");
    }

    #[test]
    fn salir_sin_guardar_exige_confirmar_y_entonces_sale() {
        let mut app = app(true);
        open_project(&mut app, true);
        close_with_broken_disk(&mut app, None);
        // Confirmar sin haber pedido antes no hace nada.
        press(&mut app, HeaderAction::ConfirmDiscard);
        frame(&mut app, 0.016);
        assert!(!exited(&app));
        press(&mut app, HeaderAction::AskDiscard);
        frame(&mut app, 0.016);
        assert!(!exited(&app), "pedir salir no sale: pide confirmacion");
        press(&mut app, HeaderAction::CancelDiscard);
        frame(&mut app, 0.016);
        assert!(!exited(&app));
        press(&mut app, HeaderAction::AskDiscard);
        press(&mut app, HeaderAction::ConfirmDiscard);
        frame(&mut app, 0.016);
        assert!(exited(&app));
    }

    #[test]
    fn exportar_mi_version_al_cerrar_entrega_el_documento_en_pantalla() {
        let mut app = app(true);
        open_project(&mut app, true);
        close_with_broken_disk(&mut app, None);
        press(&mut app, HeaderAction::ExportMine);
        frame(&mut app, 0.016);
        let ready = app.world_mut().resource_mut::<ExportReadyRes>().0.take();
        let ready = ready.expect("debio entregar el archivo");
        assert_eq!(ready.file_name, "proyecto.origami", "la sesion de prueba no tiene nombre");
        assert_eq!(
            ready.bytes,
            formats::project::save_project("", &editado(), None).into_bytes(),
            "los bytes son los del documento en pantalla"
        );
        assert!(!exited(&app), "exportar no cierra la ventana");
    }

    #[test]
    fn reintentar_tras_el_fallo_guarda_y_sale() {
        let mut app = app(true);
        open_project(&mut app, true);
        close_with_broken_disk(&mut app, Some(1));
        assert!(!exited(&app));
        press(&mut app, HeaderAction::RetryLeave);
        for _ in 0..8 {
            frame(&mut app, 0.016);
        }
        assert!(exited(&app), "al reintentar con el disco sano se guarda y se sale");
    }

    /// Sin nada que perder, un fallo del almacen tampoco retiene a nadie.
    #[test]
    fn sin_cambios_pendientes_un_fallo_al_cerrar_no_retiene() {
        let mut app = app(true);
        open_project(&mut app, true);
        inject_quota(&app, None);
        close_window(&mut app);
        for _ in 0..8 {
            frame(&mut app, 0.016);
        }
        assert!(exited(&app));
    }

    #[test]
    fn sin_cambios_pendientes_con_el_almacen_colgado_sale_a_los_dos_segundos() {
        let mut app = app(false);
        open_project(&mut app, true);
        close_window(&mut app);
        frame(&mut app, 0.016);
        assert!(!exited(&app));
        frame(&mut app, 2.1);
        assert!(exited(&app));
    }

    #[test]
    fn un_proyecto_de_solo_lectura_sale_sin_esperar_a_guardar() {
        let mut app = app(false);
        open_project(&mut app, false);
        close_window(&mut app);
        frame(&mut app, 0.016);
        assert!(exited(&app));
    }

    #[test]
    fn cerrar_mientras_se_vuelve_a_proyectos_cambia_el_destino_a_salir() {
        let mut app = app(false);
        open_project(&mut app, true);
        app.world_mut().resource_mut::<ProjectSessionRes>().apply(HeaderAction::Back);
        close_window(&mut app);
        frame(&mut app, 0.016);
        let session = app.world().resource::<ProjectSessionRes>();
        assert_eq!(session.leaving().map(Leaving::then), Some(AfterLeave::Exit));
    }

    #[test]
    fn el_cierre_con_la_sesion_vacia_no_toca_el_almacen() {
        let mut app = app(true);
        close_window(&mut app);
        frame(&mut app, 0.016);
        assert!(exited(&app));
        assert!(app.world_mut().non_send_resource_mut::<StoreClientRes>().drain().is_empty());
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;
    use engine::planar::SegmentAssignment;
    use project_store::{IdSource, RandomIdsForTests};

    fn pid() -> ProjectId {
        RandomIdsForTests::new(8).new_id()
    }

    fn fp() -> Fingerprint {
        Fingerprint::of(b"abierto")
    }

    fn editado() -> EditorDocument {
        let mut doc = EditorDocument::default();
        doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
        doc
    }

    fn sesion(writable: bool) -> ProjectSessionRes {
        ProjectSessionRes::begin(pid(), writable, fp(), EditorDocument::default(), None)
            .named("Grulla")
    }

    fn envelope(id: u64, result: Result<StoreReply, StoreError>) -> StoreEnvelope {
        StoreEnvelope { id: ReqId(id), result }
    }

    fn saved_ok(s: &ProjectSessionRes) -> Result<StoreReply, StoreError> {
        let meta = project_store::ProjectMeta {
            id: s.id().unwrap(),
            name: project_store::ProjectName::parse("Grulla").unwrap(),
            created_at: project_store::UtcMillis(0),
            modified_at: project_store::UtcMillis(0),
            trashed_at: None,
            format_version: 1,
            revision: 1,
        };
        Ok(StoreReply::Saved(project_store::Saved {
            fingerprint: Fingerprint::of(b"guardado"),
            meta,
            cache_stale: false,
        }))
    }

    /// PM-EXP-1: con cambios sin guardar, exportar FUERZA el guardado y solo
    /// entonces pide los bytes guardados.
    #[test]
    fn exportar_con_cambios_guarda_primero_y_luego_pide_el_export() {
        let mut s = sesion(true);
        let doc = editado();
        s.request_export();
        let Some(StoreRequest::Save { thumb, .. }) = s.export_step(&doc, None) else {
            panic!("debio guardar antes de exportar")
        };
        assert_eq!(thumb, ThumbPolicy::Skip);
        s.attach(ReqId(7));
        // Mientras guarda, no pide nada más.
        assert_eq!(s.export_step(&doc, None), None);
        let ok = saved_ok(&s);
        assert!(s.on_reply(&envelope(7, ok)));
        let Some(StoreRequest::Export { id }) = s.export_step(&doc, None) else {
            panic!("debio pedir el export tras guardar")
        };
        assert_eq!(Some(id), s.id());
        s.attach(ReqId(8));
        assert!(s.take_export_result().is_none(), "aun no ha llegado");
        s.on_reply(&envelope(8, Ok(StoreReply::Exported(b"bytes".to_vec()))));
        assert_eq!(s.take_export_result(), Some(Ok(b"bytes".to_vec())));
        assert_eq!(s.take_export_result(), None, "se entrega una sola vez");
        assert_eq!(s.export_step(&doc, None), None, "vuelve a reposo");
    }

    #[test]
    fn exportar_sin_cambios_no_guarda_y_pide_el_export_directo() {
        let mut s = sesion(true);
        let doc = EditorDocument::default();
        s.request_export();
        assert!(matches!(s.export_step(&doc, None), Some(StoreRequest::Export { .. })));
    }

    /// W2: si el guardado forzado falla NO se exporta lo antiguo del disco, pero
    /// tampoco se deja al usuario sin salida: se entrega SU versión, la de memoria.
    #[test]
    fn si_el_guardado_forzado_falla_se_exporta_la_version_en_memoria() {
        for fallo in [
            StoreError::QuotaExceeded,
            StoreError::NotFound,
            StoreError::Io("disco lleno".into()),
            StoreError::InTrash,
            StoreError::Conflict { current: Fingerprint::of(b"otra ventana") },
        ] {
            let mut s = sesion(true);
            let doc = editado();
            s.request_export();
            let Some(StoreRequest::Save { .. }) = s.export_step(&doc, None) else { panic!("Save") };
            s.attach(ReqId(7));
            s.on_reply(&envelope(7, Err(fallo.clone())));
            let Some(Ok(bytes)) = s.take_export_result() else {
                panic!("debio exportar: {fallo:?}")
            };
            let file =
                formats::project::load_project(std::str::from_utf8(&bytes).unwrap()).unwrap();
            assert_eq!(file.document, doc, "{fallo:?}: la version de la pantalla");
            assert_eq!(s.export_step(&doc, None), None, "no se pide el export al disco");
        }
    }

    #[test]
    fn en_solo_lectura_exporta_lo_guardado_sin_intentar_guardar() {
        let mut s = sesion(false);
        let doc = editado();
        s.request_export();
        assert!(matches!(s.export_step(&doc, None), Some(StoreRequest::Export { .. })));
    }

    #[test]
    fn con_un_guardado_en_vuelo_espera_su_respuesta() {
        let mut s = sesion(true);
        let doc = editado();
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &doc, None).is_some());
        s.attach(ReqId(3));
        s.request_export();
        assert_eq!(s.export_step(&doc, None), None);
    }

    #[test]
    fn sin_proyecto_no_hay_nada_que_exportar() {
        let mut s = ProjectSessionRes::default();
        s.request_export();
        assert_eq!(s.export_step(&EditorDocument::default(), None), None);
    }

    #[test]
    fn un_error_del_export_llega_como_texto() {
        let mut s = sesion(true);
        let doc = EditorDocument::default();
        s.request_export();
        s.export_step(&doc, None);
        s.attach(ReqId(9));
        s.on_reply(&envelope(9, Err(StoreError::NotFound)));
        assert!(matches!(s.take_export_result(), Some(Err(_))));
    }

    #[test]
    fn nombres_de_archivo_saneados() {
        assert_eq!(export_file_name("Grulla"), "Grulla.origami");
        assert_eq!(export_file_name("a/b\\c:d*e?f\"g<h>i|j"), "a_b_c_d_e_f_g_h_i_j.origami");
        assert_eq!(export_file_name("  Mi grulla  "), "Mi grulla.origami");
        assert_eq!(export_file_name("   "), "proyecto.origami");
        assert_eq!(export_file_name(""), "proyecto.origami");
        assert_eq!(export_file_name("ñandú"), "ñandú.origami");
        assert_eq!(export_file_name("con\u{7}control"), "con_control.origami");
        assert_eq!(export_file_name("..."), "proyecto.origami", "solo puntos no es un nombre");
    }

    /// S6: Windows reserva estos nombres (con o sin extensión, sin distinguir
    /// mayúsculas) y no admite puntos ni espacios finales.
    #[test]
    fn nombres_de_archivo_sin_reservados_de_windows_ni_finales_invalidos() {
        let casos = [
            ("CON", "_CON.origami"),
            ("con", "_con.origami"),
            ("Prn", "_Prn.origami"),
            ("AUX", "_AUX.origami"),
            ("nul", "_nul.origami"),
            ("COM1", "_COM1.origami"),
            ("com9", "_com9.origami"),
            ("LPT1", "_LPT1.origami"),
            ("lpt9", "_lpt9.origami"),
            ("CON.txt", "_CON.txt.origami"),
            ("nul.v2", "_nul.v2.origami"),
            ("  con  ", "_con.origami"),
            // Parecidos que SI son nombres válidos.
            ("COM0", "COM0.origami"),
            ("COM10", "COM10.origami"),
            ("CONSOLA", "CONSOLA.origami"),
            ("Mi CON", "Mi CON.origami"),
            ("LPT", "LPT.origami"),
            // Puntos y espacios finales.
            ("Grulla.", "Grulla.origami"),
            ("Grulla. .", "Grulla.origami"),
            ("Grulla . ", "Grulla.origami"),
            (" . ", "proyecto.origami"),
            ("con.", "_con.origami"),
        ];
        for (entrada, esperado) in casos {
            assert_eq!(export_file_name(entrada), esperado, "entrada {entrada:?}");
        }
    }
}
