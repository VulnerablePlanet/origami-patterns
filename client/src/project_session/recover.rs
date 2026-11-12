//! Los caminos de RECUPERACIÓN de la sesión (T17.2): qué se le ofrece al usuario
//! cuando otra ventana tiene el proyecto («Abrir igualmente», «Exportar copia») o
//! cuando guardar chocó con lo que guardó otra ventana («Guardar como copia»,
//! «Sobrescribir», «Exportar»).
//!
//! Todo es LÓGICA PURA sobre [`ProjectSessionRes`]: el banner solo pinta lo que
//! [`ProjectSessionRes::banner`] dice y devuelve la [`BannerAction`] pulsada.
//! Es un submódulo de `project_session` para ver sus campos privados sin ensanchar
//! su API pública.

use super::*;
use bevy_egui::egui;

/// Un botón del banner de la sesión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerAction {
    /// Solo lectura: pedir editar igualmente (abre la advertencia).
    OpenAnyway,
    /// La advertencia: «Continuar».
    ConfirmOpenAnyway,
    /// La advertencia: «Cancelar».
    CancelOpenAnyway,
    /// Sacar a un archivo lo que hay en disco.
    ExportCopy,
    /// Conflicto: guardar MI versión como proyecto nuevo y seguir en él.
    SaveCopy,
    /// Conflicto: pisar lo de la otra ventana con MI versión.
    Overwrite,
    /// Conflicto o papelera: sacar a un archivo MI versión (la de la pantalla).
    ExportMine,
    /// Papelera: sacar el proyecto de la papelera y reintentar el guardado.
    Restore,
    /// Quitar un aviso informativo.
    Dismiss,
}

impl BannerAction {
    pub fn label(self) -> &'static str {
        match self {
            BannerAction::OpenAnyway => "Abrir igualmente",
            BannerAction::ConfirmOpenAnyway => "Continuar",
            BannerAction::CancelOpenAnyway => "Cancelar",
            BannerAction::ExportCopy => "Exportar copia",
            BannerAction::SaveCopy => "Guardar como copia",
            BannerAction::Overwrite => "Sobrescribir",
            BannerAction::ExportMine => "Exportar",
            BannerAction::Dismiss => "Entendido",
            BannerAction::Restore => "Restaurar",
        }
    }
}

/// Lo que el banner de la sesión dice y ofrece ahora mismo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Banner {
    pub text: String,
    /// `true` = merece color de aviso (peligro de perder cambios).
    pub warning: bool,
    pub actions: Vec<BannerAction>,
}

/// En qué punto está «Guardar como copia».
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) enum CopyPhase {
    #[default]
    Idle,
    /// Pedido: falta enviar el `Create` (con una instantánea de lo que hay en pantalla).
    Wanted,
    /// `Create` enviado; la instantánea es lo que se guardará en la copia.
    Creating { req: Option<ReqId>, document: Box<EditorDocument>, view: Option<ViewPrefs> },
    /// Copia creada; falta (o está en vuelo) el `Save` de la instantánea.
    Saving {
        req: Option<ReqId>,
        sent: bool,
        id: ProjectId,
        name: String,
        document: Box<EditorDocument>,
        view: Option<ViewPrefs>,
    },
}

/// El estado de estos flujos dentro de la sesión.
#[derive(Debug, Clone, Default)]
pub(super) struct RecoverState {
    /// Se mostró la advertencia de «Abrir igualmente».
    pub(super) confirming_open_anyway: bool,
    /// Se abrió «igualmente»: se edita SIN el bloqueo (la huella protege).
    pub(super) forced: bool,
    pub(super) copy: CopyPhase,
    /// Qué pasó con la última copia (para el banner).
    pub(super) notice: Option<String>,
    /// Peticiones que deja una copia terminada (soltar, bloquear, sesión activa).
    pub(super) followups: Vec<StoreRequest>,
    /// Se pidió exportar MI versión (la de la pantalla).
    pub(super) export_mine: bool,
    /// Se pidió «Restaurar» de la papelera (falta enviar la petición).
    pub(super) restore_wanted: bool,
    /// La petición de restaurar ya enviada, a la espera de respuesta.
    pub(super) restore_req: Option<ReqId>,
}

/// El nombre de la copia: «<nombre> (copia)», recortado para no pasar de 120.
pub fn copy_name(name: &str) -> String {
    const SUFFIX: &str = " (copia)";
    let base = name.trim();
    let base = if base.is_empty() { "Proyecto" } else { base };
    let room = crate::rename::NAME_LIMIT.saturating_sub(SUFFIX.chars().count());
    let base: String = base.chars().take(room).collect();
    format!("{}{SUFFIX}", base.trim_end())
}

const PROBLEM_COPY: &str = "No se pudo guardar la copia";

impl ProjectSessionRes {
    /// ¿Se editó «igualmente», sin tener el bloqueo?
    pub fn is_forced(&self) -> bool {
        self.recover.forced
    }

    /// Lo que el banner dice y ofrece. `None` si no hay nada que decir.
    pub fn banner(&self) -> Option<Banner> {
        self.id?;
        // Al despedirse manda el encabezado (reintentar, seguir editando…).
        if self.leaving.is_some() {
            return None;
        }
        let r = &self.recover;
        if r.copy != CopyPhase::Idle {
            return Some(Banner {
                text: "Guardando tu versión como una copia…".into(),
                warning: false,
                actions: Vec::new(),
            });
        }
        if !self.writable {
            return Some(if r.confirming_open_anyway {
                Banner {
                    text: "Si editas igualmente puedes perder cambios: la otra ventana también \
                           puede guardar. La que guarde después recibirá un aviso de conflicto \
                           antes de pisar nada."
                        .into(),
                    warning: true,
                    actions: vec![BannerAction::ConfirmOpenAnyway, BannerAction::CancelOpenAnyway],
                }
            } else {
                Banner {
                    text: "Este proyecto está abierto en otra ventana. Estás en modo solo \
                           lectura."
                        .into(),
                    warning: false,
                    actions: vec![BannerAction::OpenAnyway, BannerAction::ExportCopy],
                }
            });
        }
        let lead = r.notice.as_deref().map(|n| format!("{n} ")).unwrap_or_default();
        match &self.problem {
            Some(SaveProblem::Conflict { .. }) => Some(Banner {
                text: format!(
                    "{lead}Este proyecto cambió en otra ventana. Tu versión sigue aquí, en \
                     memoria: elige qué hacer con ella."
                ),
                warning: true,
                actions: vec![
                    BannerAction::SaveCopy,
                    BannerAction::Overwrite,
                    BannerAction::ExportMine,
                ],
            }),
            Some(SaveProblem::InTrash) => Some(Banner {
                text: format!(
                    "{lead}Este proyecto se movió a la papelera desde otra ventana. Tu versión \
                     sigue aquí, en memoria."
                ),
                warning: true,
                actions: vec![BannerAction::Restore, BannerAction::ExportMine],
            }),
            Some(SaveProblem::Gone) => Some(Banner {
                text: format!(
                    "{lead}Este proyecto ya no existe (se eliminó desde otra ventana). Tu versión \
                     sigue aquí, en memoria: guárdala como una copia o sácala a un archivo."
                ),
                warning: true,
                actions: vec![BannerAction::SaveCopy, BannerAction::ExportMine],
            }),
            Some(SaveProblem::Busy) => None,
            Some(SaveProblem::Failed(why)) => Some(Banner {
                text: format!(
                    "{lead}No se pudo guardar tu trabajo: {why} Tu versión sigue aquí, en \
                     memoria, y se reintentará. Si el problema continúa, sácala a un archivo."
                ),
                warning: true,
                actions: vec![BannerAction::ExportMine],
            }),
            _ => r.notice.as_ref().map(|n| Banner {
                text: n.clone(),
                warning: false,
                actions: vec![BannerAction::Dismiss],
            }),
        }
    }

    /// Ejecuta un botón del banner.
    pub fn apply_banner(&mut self, action: BannerAction) {
        if self.id.is_none() {
            return;
        }
        match action {
            BannerAction::OpenAnyway => {
                if !self.writable {
                    self.recover.confirming_open_anyway = true;
                }
            }
            BannerAction::CancelOpenAnyway => self.recover.confirming_open_anyway = false,
            BannerAction::ConfirmOpenAnyway => {
                // Solo vale tras la advertencia: saltársela no desbloquea.
                if !self.writable && self.recover.confirming_open_anyway {
                    self.recover.confirming_open_anyway = false;
                    self.recover.forced = true;
                    self.writable = true;
                }
            }
            BannerAction::ExportCopy => self.request_export(),
            BannerAction::SaveCopy => {
                let conflict =
                    matches!(self.problem, Some(SaveProblem::Conflict { .. } | SaveProblem::Gone));
                if conflict && self.recover.copy == CopyPhase::Idle {
                    self.recover.notice = None;
                    self.recover.copy = CopyPhase::Wanted;
                }
            }
            BannerAction::Overwrite => {
                self.recover.notice = None;
                self.overwrite_requested = true;
            }
            BannerAction::ExportMine => self.recover.export_mine = true,
            BannerAction::Dismiss => self.recover.notice = None,
            BannerAction::Restore => {
                if self.problem == Some(SaveProblem::InTrash) && self.recover.restore_req.is_none()
                {
                    self.recover.notice = None;
                    self.recover.restore_wanted = true;
                }
            }
        }
    }

    /// ¿Hay una «Guardar como copia» a medias (creada o guardándose)? Salir ahora dejaría
    /// una copia vacía en la lista: la despedida espera a que termine.
    pub(super) fn copy_in_flight(&self) -> bool {
        matches!(self.recover.copy, CopyPhase::Creating { .. } | CopyPhase::Saving { .. })
    }

    /// Una copia que aún no salió (pedida pero sin enviar) se descarta al despedirse:
    /// no ha creado nada que dejar a medias.
    pub(super) fn cancel_unsent_copy(&mut self) {
        if self.recover.copy == CopyPhase::Wanted {
            self.recover.copy = CopyPhase::Idle;
        }
    }

    /// El siguiente paso de «Guardar como copia»: la petición que toca enviar (y
    /// hay que anotar con [`Self::attach_copy`]).
    pub fn copy_step(
        &mut self,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
    ) -> Option<StoreRequest> {
        match &mut self.recover.copy {
            CopyPhase::Wanted => {
                self.recover.copy =
                    CopyPhase::Creating { req: None, document: Box::new(document.clone()), view };
                Some(StoreRequest::Create { name: Some(copy_name(&self.name)) })
            }
            CopyPhase::Saving { sent: sent @ false, id, document, view, .. } => {
                *sent = true;
                // Lo que se copia es lo que había al pedir la copia: lo que se dibuje
                // mientras tanto seguirá «sin guardar» en la copia.
                Some(StoreRequest::Save {
                    id: *id,
                    document: document.clone(),
                    view: *view,
                    expected: None,
                    thumb: ThumbPolicy::regenerate(),
                })
            }
            _ => None,
        }
    }

    /// Anota el id con el que se envió el último paso de la copia.
    pub fn attach_copy(&mut self, id: ReqId) {
        match &mut self.recover.copy {
            CopyPhase::Creating { req: req @ None, .. } => *req = Some(id),
            CopyPhase::Saving { req: req @ None, sent: true, .. } => *req = Some(id),
            _ => {}
        }
    }

    /// Las peticiones que deja una copia terminada (una sola vez).
    pub fn take_followups(&mut self) -> Vec<StoreRequest> {
        std::mem::take(&mut self.recover.followups)
    }

    /// Los bytes del `.origami` de MI versión (la de la pantalla), si se pidió
    /// «Exportar» ante un conflicto. Una sola vez.
    pub fn take_memory_export(
        &mut self,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
    ) -> Option<Vec<u8>> {
        if !std::mem::take(&mut self.recover.export_mine) {
            return None;
        }
        Some(formats::project::save_project(&self.name, document, view).into_bytes())
    }

    /// W2: la petición de «Restaurar» pendiente de enviar (y de anotar con
    /// [`Self::attach_restore`]).
    pub fn restore_step(&mut self) -> Option<StoreRequest> {
        if !self.recover.restore_wanted {
            return None;
        }
        self.recover.restore_wanted = false;
        match (self.id, &self.problem) {
            (Some(id), Some(SaveProblem::InTrash)) => Some(StoreRequest::Restore { id }),
            _ => None,
        }
    }

    pub fn attach_restore(&mut self, req: ReqId) {
        self.recover.restore_req = Some(req);
    }

    /// La respuesta a «Restaurar». Restaurado, el problema se va y el guardado se
    /// reintenta YA (no tras otro periodo entero). `true` si era suya.
    pub(super) fn on_restore_reply(&mut self, reply: &StoreEnvelope) -> bool {
        if self.recover.restore_req != Some(reply.id) {
            return false;
        }
        self.recover.restore_req = None;
        match &reply.result {
            Ok(StoreReply::Restored(_)) => {
                self.problem = None;
                self.elapsed = AUTOSAVE_PERIOD_SECS;
            }
            Ok(_) => self.recover.notice = Some("No se pudo restaurar el proyecto.".into()),
            Err(e) => {
                self.recover.notice = Some(format!("No se pudo restaurar el proyecto: {e}"));
            }
        }
        true
    }

    fn copy_failed(&mut self, why: impl std::fmt::Display) {
        self.recover.copy = CopyPhase::Idle;
        self.recover.notice = Some(format!("{PROBLEM_COPY}: {why}."));
    }

    /// La respuesta a un paso de la copia. `true` si era suya.
    pub(super) fn on_copy_reply(&mut self, reply: &StoreEnvelope) -> bool {
        match std::mem::take(&mut self.recover.copy) {
            CopyPhase::Creating { req: Some(req), document, view } if req == reply.id => {
                match &reply.result {
                    Ok(StoreReply::Created(meta)) => {
                        self.recover.copy = CopyPhase::Saving {
                            req: None,
                            sent: false,
                            id: meta.id,
                            name: meta.name.as_str().to_string(),
                            document,
                            view,
                        };
                    }
                    Ok(_) => self.copy_failed("respuesta inesperada del almacén"),
                    Err(e) => self.copy_failed(e),
                }
                true
            }
            CopyPhase::Saving { req: Some(req), id, name, document, view, .. }
                if req == reply.id =>
            {
                match &reply.result {
                    Ok(StoreReply::Saved(saved)) => {
                        let old = self.id;
                        let gone = self.problem == Some(SaveProblem::Gone);
                        self.id = Some(id);
                        self.writable = true;
                        self.fingerprint = Some(saved.fingerprint);
                        self.last_saved = Some(*document);
                        self.last_view = view;
                        self.problem = None;
                        self.in_flight = None;
                        self.elapsed = 0.0;
                        self.recover.forced = false;
                        self.recover.confirming_open_anyway = false;
                        self.name = name.clone();
                        // El original se suelta (si lo teníamos), la copia se bloquea y
                        // pasa a ser el proyecto activo para «Reanudar».
                        if let Some(old) = old {
                            self.recover.followups.push(StoreRequest::Release { id: old });
                        }
                        self.recover.followups.push(StoreRequest::Acquire { id });
                        self.recover.followups.push(StoreRequest::SetSession { active: Some(id) });
                        self.recover.notice = Some(if gone {
                            format!(
                                "Se guardó tu versión como «{name}». Sigues trabajando en la \
                                 copia; el original ya no existe."
                            )
                        } else {
                            format!(
                                "Se guardó tu versión como «{name}». Sigues trabajando en la \
                                 copia; el original conserva lo que guardó la otra ventana."
                            )
                        });
                    }
                    other => {
                        // La copia quedó vacía: no se deja a medias en la lista.
                        self.recover.followups.push(StoreRequest::Trash { id });
                        self.recover.followups.push(StoreRequest::Purge { id });
                        match other {
                            Err(e) => self.copy_failed(e),
                            Ok(_) => self.copy_failed("respuesta inesperada del almacén"),
                        }
                    }
                }
                true
            }
            other => {
                self.recover.copy = other;
                false
            }
        }
    }
}

/// Pinta el banner de la sesión bajo la barra superior y devuelve el botón pulsado.
pub fn paint_banner(ctx: &egui::Context, banner: &Banner) -> Option<BannerAction> {
    let mut pressed = None;
    egui::TopBottomPanel::top("project_banner").show(ctx, |ui| {
        ui.horizontal_wrapped(|ui| {
            let color = if banner.warning {
                egui::Color32::from_rgb(220, 170, 60)
            } else {
                ui.visuals().text_color()
            };
            ui.colored_label(color, &banner.text);
            for action in &banner.actions {
                let button = ui.button(action.label());
                // Ante una advertencia, el foco empieza en la salida SEGURA.
                if *action == BannerAction::CancelOpenAnyway {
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

/// Pinta el banner de la sesión (si lo hay) y ejecuta el botón pulsado.
pub fn project_banner_ui(
    mut contexts: bevy_egui::EguiContexts,
    mut session: ResMut<ProjectSessionRes>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    if let Some(banner) = session.banner() {
        if let Some(action) = paint_banner(ctx, &banner) {
            session.apply_banner(action);
        }
    }
    Ok(())
}
