//! La pantalla de PROYECTOS (versión mínima de F3): la lista de tarjetas, crear
//! uno nuevo, abrir uno y «Reanudar». F4 le añade miniaturas, búsqueda, papelera
//! y renombrado; aquí está lo imprescindible para trabajar con proyectos.
//!
//! Dos mitades, como el resto del cliente:
//!
//! - [`ProjectsScreenRes`] es la MÁQUINA DE ESTADOS: recibe respuestas del
//!   almacén, decide la siguiente petición y, cuando un proyecto ya está
//!   cargado, entrega un [`PendingOpen`]. No sabe de egui ni de Bevy.
//! - [`paint_projects`] solo PINTA y anota lo que el usuario pidió
//!   ([`Intent`]); un sistema de `Update` lo ejecuta. Un botón nunca hace
//!   trabajo por su cuenta (mismo contrato que `ui.rs`).
//!
//! Abrir un proyecto son tres pasos encadenados, cada uno una petición al
//! almacén (nada espera dentro de un frame): `Acquire` (el bloqueo de edición),
//! `Open` (leer el documento) y, al llegar, la transición de pantalla. Si el
//! bloqueo lo tiene otra ventana, se abre igualmente pero en SOLO LECTURA.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use editor_core::document::EditorDocument;
use formats::project::ViewPrefs;
use project_store::{
    Fingerprint, Health, ListedProject, MigrationOutcome, ProjectId, StoreError, UtcMillis,
};
use std::collections::HashMap;

use crate::app_screen::{AppScreenRes, ScreenSet, Transition};
use crate::project_store::env::SystemClock;
use crate::project_store::{
    poll_store_replies, ReqId, StoreClientRes, StoreEnvelope, StoreReply, StoreReplyMsg,
    StoreRequest,
};
use crate::projects_view::{matches_query, relative_time, sorted_projects};

/// Dos «Nuevo proyecto» más seguidos que esto son el mismo clic (antirrebote).
pub const NEW_DEBOUNCE_SECS: f64 = 0.1;

/// Cuántos avisos como máximo conserva la lista (los más recientes).
pub const MAX_NOTICES: usize = 5;
/// Segundos que dura un aviso informativo.
pub const NOTICE_INFO_SECS: f32 = 20.0;
/// Segundos de espera a que el almacén conteste a «crear / abrir» antes de rendirse.
pub const FLOW_TIMEOUT_SECS: f32 = 15.0;

/// Un proyecto ya leído del almacén, listo para que el editor lo adopte.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingOpen {
    pub id: ProjectId,
    pub name: String,
    /// `false` = lo tiene abierto otra ventana: se mira, no se edita.
    pub writable: bool,
    pub fingerprint: Fingerprint,
    pub document: EditorDocument,
    pub view: Option<ViewPrefs>,
    /// Lo que el editor debe decir al llegar (p. ej. «solo lectura»).
    pub message: Option<String>,
}

/// El documento recién abierto, a la espera de que la transición de pantalla lo
/// adopte (después de vaciar los recursos de sesión del proyecto anterior).
#[derive(Resource, Default, Debug)]
pub struct PendingOpenRes(pub Option<PendingOpen>);

/// Gravedad de un aviso de la pantalla de proyectos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

/// Un aviso no modal de la pantalla de proyectos.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub text: String,
    pub level: Level,
    /// Un botón «Abrir» que lleva a este proyecto.
    pub open: Option<ProjectId>,
    /// El detalle técnico (el error del almacén), plegado bajo «Detalles».
    pub details: Option<String>,
    /// Segundos que le quedan antes de desaparecer solo (`None`: se queda hasta cerrarlo).
    pub ttl: Option<f32>,
    /// Lo dijo una importacion: la siguiente importacion (o abrir otro proyecto) lo retira,
    /// para que un aviso viejo no conviva con el nuevo ni su «Abrir» lleve al proyecto anterior.
    pub from_import: bool,
}

/// Qué es una tarjeta de la lista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardKind {
    /// El proyecto que estaba abierto al cerrarse la aplicación sin despedirse.
    Resume,
    Project,
}

/// Una tarjeta ya lista para pintar.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub kind: CardKind,
    pub id: ProjectId,
    pub name: String,
    pub when: String,
    pub locked_elsewhere: bool,
    pub damaged: Option<String>,
    pub highlighted: bool,
    /// Se está editando su nombre.
    pub renaming: bool,
    /// El almacén la está abriendo ahora mismo («Abriendo…» en la tarjeta).
    pub opening: bool,
}

/// Lo que se ofrece EN LA FILA de un proyecto dañado (T17.3), en lugar de abrirlo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    /// Sacar los bytes tal cual están, para intentar rescatarlos a mano.
    ExportRaw,
    Delete,
}

impl RowAction {
    pub fn label(self) -> &'static str {
        match self {
            RowAction::ExportRaw => "Exportar bruto",
            RowAction::Delete => "Eliminar",
        }
    }
}

impl Card {
    /// Las acciones de la fila de una tarjeta DAÑADA; vacío si está sana (sus acciones
    /// son las del menú «⋯»).
    pub fn row_actions(&self) -> Vec<RowAction> {
        if self.damaged.is_some() {
            vec![RowAction::ExportRaw, RowAction::Delete]
        } else {
            Vec::new()
        }
    }
}

/// La carpeta de proyectos no se puede usar: la pantalla no enseña la lista, enseña
/// esto. NUNCA se crea otra carpeta en silencio (PM-LOC-4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootProblem {
    /// Lo que pasa, en una frase para el usuario.
    pub message: String,
    /// El motivo técnico (se enseña como detalle).
    pub detail: String,
    /// La carpeta por defecto, si el usuario quiere usarla.
    pub default_dir: Option<std::path::PathBuf>,
    /// ¿Tiene sentido «Reintentar»?
    pub can_retry: bool,
}

/// Lo que el usuario eligió ante un [`RootProblem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootChoice {
    Retry,
    UseDefault,
    /// «Elegir otra»: abre el selector de carpetas (solo escritorio).
    ChooseOther,
}

/// Un archivo que el usuario eligió para importar: su nombre y sus bytes (o por qué
/// no se pudo leer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingFile {
    pub name: String,
    pub bytes: Result<Vec<u8>, String>,
}

/// Lo más que se importa de una vez. Más que cualquier uso real; es un tope para que un
/// arrastre accidental (una carpeta entera de PDF) no deje la aplicación decodificando
/// minutos.
pub const MAX_IMPORT_FILES: usize = 24;

/// Un archivo ya decodificado (o con la causa de por qué no se pudo), de vuelta del hilo.
struct Planned {
    batch: u64,
    name: String,
    result: Result<(crate::file_io::IncomingPlan, Vec<u8>), crate::import_alert::ImportFailure>,
}

fn plan_one(batch: u64, name: String, bytes: Vec<u8>) -> Planned {
    let result = crate::file_io::plan_incoming(&name, &bytes).map(|plan| (plan, bytes));
    Planned { batch, name, result }
}

/// El canal por el que vuelven los archivos decodificados en otro hilo. En las pruebas y
/// en la web (sin hilos) se decodifica en línea.
struct Planner {
    inline: bool,
    tx: std::sync::mpsc::Sender<Planned>,
    rx: std::sync::Mutex<std::sync::mpsc::Receiver<Planned>>,
}

impl Planner {
    fn new() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Planner {
            inline: cfg!(any(test, target_arch = "wasm32")),
            tx,
            rx: std::sync::Mutex::new(rx),
        }
    }
}

impl std::fmt::Debug for Planner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Planner").field("inline", &self.inline).finish()
    }
}

/// Los archivos de UNA importación. Se avisa UNA vez al terminar el último.
#[derive(Debug, Default)]
struct ImportBatch {
    pending: usize,
    /// Cuántos archivos traía el lote (para decidir si se abre el resultado, D5).
    files: usize,
    /// El lote viene de los argumentos de arranque y puede abrirse al terminar.
    open_after: bool,
    created: Vec<(ProjectId, String)>,
    notes: Vec<(String, String)>,
    failed: Vec<(String, String)>,
    /// Los fallidos que merecen el diálogo de alerta (tipo no soportado o vetado).
    alerts: Vec<crate::import_alert::ImportAlert>,
}

/// D5 (`instalador-escritorio`): tras importar un lote se abre el proyecto resultante
/// solo si traía UN archivo y creó UN proyecto. Con varios, o con fallos, la lista se
/// queda a la vista con lo importado destacado.
pub fn decide_abrir_tras_importar(files: usize, created: usize) -> bool {
    files == 1 && created == 1
}

/// Que botón del aviso de actualización se pulsó.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpdateButton {
    Open,
    Dismiss,
    Install,
    Cancel,
}

/// Lo que el usuario pidió en el último fotograma pintado.
#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    New,
    Import,
    Open(ProjectId),
    DismissNotice(usize),
    Delete(ProjectId),
    Restore(ProjectId),
    Export(ProjectId),
    UndoToast(u64),
    DismissToast(u64),
    /// «Ver la versión» del aviso de actualización.
    UpdateOpen(u64),
    /// «No avisar de esta» del aviso de actualización.
    UpdateDismiss(u64),
    /// «Actualizar ahora» (o «Reintentar» tras un error) del aviso de actualización.
    UpdateInstall(u64),
    /// «Cancelar» la descarga en curso.
    UpdateCancel(u64),
    ShowTrash,
    ShowProjects,
    AskPurge(ProjectId),
    AskEmptyTrash,
    ConfirmYes,
    ConfirmNo,
    SetOrder(crate::projects_view::SortOrder),
    Search(String),
    BeginRename(ProjectId),
    RenameConfirm,
    RenameCancel,
    /// Los ajustes de la aplicación (los atiende `settings`).
    OpenSettings,
    /// Lleva el foco a una tarjeta (flechas, o tras eliminar la que lo tenía).
    FocusCard(ProjectId),
    /// Ctrl+F.
    FocusSearch,
    /// «Reintentar» tras no poder leer la lista.
    RetryList,
}

/// Qué lista enseña la pantalla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListView {
    Projects,
    Trash,
}

/// Lo que se pregunta antes de borrar para siempre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirm {
    /// `elsewhere`: otra ventana lo tiene abierto ahora mismo.
    Purge { id: ProjectId, name: String, elsewhere: bool },
    /// `elsewhere`: cuántos de ellos están abiertos en otra ventana.
    EmptyTrash { count: usize, elsewhere: usize },
}

impl Confirm {
    /// La pregunta que ve el usuario. Si otra ventana tiene abierto lo que se va a
    /// borrar, se dice: esa ventana seguiría editando algo que va a desaparecer.
    pub fn text(&self) -> String {
        match self {
            Confirm::Purge { name, elsewhere, .. } => {
                let mut text = format!("¿Eliminar «{name}» para siempre? No se puede deshacer.");
                if *elsewhere {
                    text.push_str(&format!(
                        " «{name}» está abierto en otra ventana: allí dejará de poder guardarse."
                    ));
                }
                text
            }
            Confirm::EmptyTrash { count, elsewhere } => {
                let projects = if *count == 1 {
                    "1 proyecto".to_string()
                } else {
                    format!("{count} proyectos")
                };
                let mut text =
                    format!("¿Vaciar la papelera? Se eliminarán {projects} para siempre.");
                if *elsewhere > 0 {
                    let cuantos = if *elsewhere == 1 {
                        "1 de ellos está abierto".to_string()
                    } else {
                        format!("{elsewhere} de ellos están abiertos")
                    };
                    text.push_str(&format!(" {cuantos} en otra ventana."));
                }
                text
            }
        }
    }
}

/// Para qué se creó un proyecto.
#[derive(Debug, Clone, PartialEq)]
enum Tag {
    List,
    Session,
    Create,
    Acquire { id: ProjectId },
    Open { id: ProjectId, writable: bool },
    // Un «crear / abrir» al que se dejó de esperar (tope de FLOW_TIMEOUT_SECS): su
    // respuesta aún puede llegar y, si trae un bloqueo propio, hay que soltarlo (L19d).
    Abandoned(Box<Tag>),
    Migrate,
    ImportProject { batch: u64, name: String },
    ImportCreate { batch: u64, name: String, pattern: Box<crate::file_io::PatternImport> },
    ImportSave { batch: u64, name: String, id: ProjectId, note: Option<String> },
    Trash { id: ProjectId, name: String },
    Restore { name: String },
    Purge { id: ProjectId },
    PurgeExpired,
    Export { name: String },
    Rename { id: ProjectId },
    Prefs,
    SetSort,
    AckDurability,
    Thumb { id: ProjectId, stamp: UtcMillis },
}

/// Cuántas miniaturas se retienen como máximo (texturas incluidas), además del recorte
/// visible. Cubre varias pantallas de scroll; más allá se sueltan las menos recientes.
pub const MAX_THUMB_SLOTS: usize = 96;

/// La miniatura de un proyecto en la pantalla. `stamp` es la fecha de modificación con
/// la que se pidió: si el proyecto cambia, la miniatura vieja ya no vale.
#[derive(Debug)]
struct ThumbSlot {
    stamp: UtcMillis,
    /// Cuándo se vio por última vez (el orden de expulsión: la menos reciente primero).
    used: u64,
    state: ThumbState,
}

enum ThumbState {
    Pending,
    /// No hay miniatura (o no se pudo leer): se pinta el marcador de papel.
    Paper,
    Ready {
        thumb: project_store::Thumb,
        texture: Option<egui::TextureHandle>,
    },
}

impl std::fmt::Debug for ThumbState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ThumbState::Pending => f.write_str("Pending"),
            ThumbState::Paper => f.write_str("Paper"),
            ThumbState::Ready { thumb, texture } => f
                .debug_struct("Ready")
                .field("size", &(thumb.width, thumb.height))
                .field("texture", &texture.is_some())
                .finish(),
        }
    }
}

/// En qué punto del «crear / abrir» se está. Solo uno a la vez: es lo que hace
/// que un doble clic abra UN proyecto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    Idle,
    Creating,
    Opening(ProjectId),
}

#[derive(Resource, Debug)]
pub struct ProjectsScreenRes {
    projects: Vec<ListedProject>,
    loaded: bool,
    /// El proyecto activo según `session.json`: candidato a «Reanudar».
    resume: Option<ProjectId>,
    notices: Vec<Notice>,
    flow: Flow,
    tags: HashMap<ReqId, Tag>,
    last_new_at: Option<f64>,
    /// Ya se pidió la lista en esta visita a la pantalla.
    visiting: bool,
    /// La lista pedida ya no vale (terminó una importación o una migración): hay que
    /// pedirla de nuevo SIN volver a «entrar» en la pantalla (H1).
    list_stale: bool,
    /// La lista no se pudo leer: la pantalla ofrece «Reintentar» en vez de «Cargando…».
    load_failed: bool,
    /// Segundos que lleva en marcha el «crear / abrir» actual.
    flow_secs: f32,
    /// Ya se entregó un proyecto: la pantalla está a punto de cambiar.
    entering: bool,
    /// El proyecto escribible ya entregado al editor: su bloqueo es el vivo y ninguna
    /// respuesta tardía de ese mismo id puede soltarlo.
    entering_id: Option<ProjectId>,
    highlight: Option<ProjectId>,
    intents: Vec<Intent>,
    /// Falta dar el foco inicial.
    focus_pending: bool,
    root_problem: Option<RootProblem>,
    root_choice: Option<RootChoice>,
    /// Lo que se añade a «No se encuentra tu carpeta»: por qué no sirvió la elegida.
    root_note: Option<String>,
    settings_requested: bool,
    /// El ajuste de carpeta está moviendo proyectos: nada de abrir ni crear.
    folder_busy: bool,
    /// La tarjeta a la que el pintado debe dar el foco (y llevar a la vista).
    focus_target: Option<ProjectId>,
    /// Falta dar el foco al cuadro de búsqueda (Ctrl+F).
    search_focus_pending: bool,
    /// El puesto con el foco en el último fotograma (para el orden de Tab y los tests).
    focused_stop: Option<crate::keyboard::Stop>,
    batches: HashMap<u64, ImportBatch>,
    planner: Planner,
    next_batch: u64,
    import_requested: bool,
    /// El resumen de la última importación terminada (lo recoge quien no pinta los avisos).
    import_report: Option<String>,
    /// El resumen de una importación de arranque que acaba abriendo SU proyecto: viaja con la
    /// apertura (`on_reply`, `Tag::Open`) hasta la barra de estado del editor.
    report_after_open: Option<(ProjectId, String)>,
    /// Las alertas de los archivos que no se pudieron importar, pendientes del diálogo.
    import_alerts: Vec<crate::import_alert::ImportAlert>,
    /// Avisos no modales con «Deshacer».
    pub toasts: crate::toasts::ToastsRes,
    /// Lo que pidieron los botones del aviso de actualización (lo ejecuta `update_check`).
    update_requests: Vec<crate::toasts::UpdateRequest>,
    view: ListView,
    confirm: Option<Confirm>,
    export_ready: Option<(String, Vec<u8>)>,
    focused: Option<ProjectId>,
    toasts_held: Vec<u64>,
    rename: crate::rename::RenameState,
    /// Falta dar el foco al cuadro de texto del renombrado.
    rename_focus_pending: bool,
    query: String,
    order: crate::projects_view::SortOrder,
    prefs_requested: bool,
    /// `durability_ack` de `prefs.json`; `None` hasta leer las preferencias (T21.4).
    durability_ack: Option<bool>,
    /// «Exportar todo» en marcha (T21.4).
    export_all: crate::web_durability::ExportAll,
    thumbs: HashMap<ProjectId, ThumbSlot>,
    viewport: std::ops::Range<usize>,
    /// Contador de «pasadas» de miniaturas (marca el uso de cada hueco).
    thumb_tick: u64,
    /// Proyecto recién importado desde los argumentos de arranque, listo para abrir.
    open_after_import: Option<ProjectId>,
}

impl Default for ProjectsScreenRes {
    fn default() -> Self {
        ProjectsScreenRes {
            projects: Vec::new(),
            loaded: false,
            resume: None,
            notices: Vec::new(),
            flow: Flow::Idle,
            tags: HashMap::new(),
            last_new_at: None,
            visiting: false,
            list_stale: false,
            load_failed: false,
            flow_secs: 0.0,
            entering: false,
            entering_id: None,
            highlight: None,
            intents: Vec::new(),
            focus_pending: true,
            root_problem: None,
            root_choice: None,
            root_note: None,
            settings_requested: false,
            folder_busy: false,
            focus_target: None,
            search_focus_pending: false,
            focused_stop: None,
            batches: HashMap::new(),
            planner: Planner::new(),
            next_batch: 1,
            import_requested: false,
            import_report: None,
            report_after_open: None,
            import_alerts: Vec::new(),
            toasts: crate::toasts::ToastsRes::default(),
            update_requests: Vec::new(),
            view: ListView::Projects,
            confirm: None,
            export_ready: None,
            focused: None,
            toasts_held: Vec::new(),
            rename: crate::rename::RenameState::default(),
            rename_focus_pending: false,
            query: String::new(),
            order: crate::projects_view::SortOrder::default(),
            prefs_requested: false,
            durability_ack: None,
            export_all: crate::web_durability::ExportAll::default(),
            thumbs: HashMap::new(),
            viewport: 0..0,
            thumb_tick: 0,
            open_after_import: None,
        }
    }
}

impl ProjectsScreenRes {
    fn track(&mut self, req: ReqId, tag: Tag) {
        self.tags.insert(req, tag);
    }

    /// Se acaba de entrar en la pantalla: pide la lista y el proyecto activo.
    /// Una visita ya iniciada no se repite.
    pub fn visit(&mut self, client: &mut StoreClientRes) {
        if self.visiting {
            return;
        }
        self.visiting = true;
        self.list_stale = false; // esta visita ya pide la lista
        self.entering = false;
        self.entering_id = None;
        // Un «crear» que ya salió (Proyecto nuevo desde el editor) sigue su curso.
        if self.flow != Flow::Creating {
            self.flow = Flow::Idle;
        }
        self.focus_pending = true;
        let list = client.submit(StoreRequest::List);
        self.track(list, Tag::List);
        let session = client.submit(StoreRequest::Session);
        self.track(session, Tag::Session);
        // El orden elegido se lee una vez por ejecución.
        if !self.prefs_requested {
            self.prefs_requested = true;
            let prefs = client.submit(StoreRequest::Prefs);
            self.track(prefs, Tag::Prefs);
        }
    }

    /// Otra pestaña cambió algún proyecto (T21.2): la lista que se ve quedó vieja y
    /// se vuelve a pedir en el siguiente fotograma, SIN re-entrar en la pantalla (el
    /// mismo camino ligero que la migración o la importación). Fuera de la pantalla
    /// no hace nada: al volver se pide la lista de todos modos.
    pub fn mark_list_stale(&mut self) {
        if self.visiting {
            self.list_stale = true;
        }
    }

    /// Vuelve a pedir la lista si quedó vieja (terminó una importación o una
    /// migración) estando ya en la pantalla. Es SOLO eso: no toca el «crear / abrir»
    /// en marcha, ni el foco, ni un renombrado (H1 + M2).
    pub fn refresh_list_if_stale(&mut self, client: &mut StoreClientRes) {
        if !self.visiting || !self.list_stale {
            return;
        }
        self.list_stale = false;
        let list = client.submit(StoreRequest::List);
        self.track(list, Tag::List);
    }

    /// Se sale de la pantalla (hacia el editor).
    pub fn leave_visit(&mut self) {
        self.visiting = false;
    }

    pub fn is_visiting(&self) -> bool {
        self.visiting
    }

    /// ¿Hay un «crear / abrir» en marcha (o ya entregado)?
    pub fn is_busy(&self) -> bool {
        self.flow != Flow::Idle || self.entering || self.folder_busy
    }

    /// ¿Falló la primera lectura de la lista? (La pantalla ofrece «Reintentar».)
    pub fn load_failed(&self) -> bool {
        self.load_failed
    }

    /// «Reintentar»: vuelve a pedir la lista.
    fn retry_list(&mut self, client: &mut StoreClientRes) {
        self.load_failed = false;
        let list = client.submit(StoreRequest::List);
        self.track(list, Tag::List);
    }

    /// Hace correr el reloj del «crear / abrir». Si el almacén no contesta en
    /// [`FLOW_TIMEOUT_SECS`] (su hilo murió, o el disco no responde), se deja de esperar:
    /// aviso, y la pantalla vuelve a admitir clics. Lo que contestara después no se
    /// entrega a nadie, pero si trae un bloqueo propio se SUELTA (`on_late_reply`).
    pub fn tick_flow(&mut self, dt: f32) {
        if self.flow == Flow::Idle {
            self.flow_secs = 0.0;
            return;
        }
        self.flow_secs += dt;
        if self.flow_secs < FLOW_TIMEOUT_SECS {
            return;
        }
        // No se tira la etiqueta: la respuesta tardía debe poder soltar su bloqueo.
        for tag in self.tags.values_mut() {
            if matches!(tag, Tag::Create | Tag::Acquire { .. } | Tag::Open { .. }) {
                *tag = Tag::Abandoned(Box::new(tag.clone()));
            }
        }
        self.flow = Flow::Idle;
        self.flow_secs = 0.0;
        self.push_notice(
            Level::Warning,
            "El almacén de proyectos no responde. Inténtalo de nuevo; si sigue igual, \
             reinicia la aplicación (tu trabajo guardado está a salvo).",
            None,
        );
    }

    pub fn notices(&self) -> &[Notice] {
        &self.notices
    }

    pub fn push_notice(&mut self, level: Level, text: impl Into<String>, open: Option<ProjectId>) {
        // Los informativos caducan solos; los avisos y errores se quedan hasta que se
        // cierran (el usuario debe poder leerlos), pero con tope y sin repetidos.
        let ttl = (level == Level::Info).then_some(NOTICE_INFO_SECS);
        self.add_notice(Notice {
            text: text.into(),
            level,
            open,
            details: None,
            ttl,
            from_import: false,
        });
    }

    /// Retira los avisos que dejo una importacion anterior.
    fn clear_import_notices(&mut self) {
        self.notices.retain(|n| !n.from_import);
    }

    /// Un fallo del almacén: la frase clara arriba y el error técnico plegado en
    /// «Detalles» (un aviso nunca es un volcado de errores).
    pub fn push_failure(&mut self, summary: impl Into<String>, error: impl std::fmt::Display) {
        self.add_notice(Notice {
            text: summary.into(),
            level: Level::Error,
            open: None,
            details: Some(error.to_string()),
            ttl: None,
            from_import: false,
        });
    }

    /// Añade un aviso: uno IGUAL a otro ya visible lo sustituye (sube al final, no se
    /// duplica) y nunca hay más de [`MAX_NOTICES`] (se van los más antiguos).
    fn add_notice(&mut self, notice: Notice) {
        self.notices.retain(|n| {
            !(n.text == notice.text && n.level == notice.level && n.open == notice.open)
        });
        self.notices.push(notice);
        let extra = self.notices.len().saturating_sub(MAX_NOTICES);
        self.notices.drain(..extra);
    }

    /// Hace correr el reloj de los avisos informativos.
    pub fn tick_notices(&mut self, dt: f32) {
        for notice in &mut self.notices {
            if let Some(ttl) = &mut notice.ttl {
                *ttl -= dt;
            }
        }
        self.notices.retain(|n| n.ttl.is_none_or(|t| t > 0.0));
    }

    pub fn dismiss_notice(&mut self, index: usize) {
        if index < self.notices.len() {
            self.notices.remove(index);
        }
    }

    pub fn root_problem(&self) -> Option<&RootProblem> {
        self.root_problem.as_ref()
    }

    pub fn set_root_problem(&mut self, problem: Option<RootProblem>) {
        self.root_problem = problem;
        self.focus_pending = true;
    }

    /// El usuario eligió qué hacer con la carpeta inaccesible.
    pub fn choose_root(&mut self, choice: RootChoice) {
        self.root_choice = Some(choice);
    }

    pub fn take_root_choice(&mut self) -> Option<RootChoice> {
        self.root_choice.take()
    }

    /// La nota que acompaña a la pantalla «No se encuentra tu carpeta» (por qué no
    /// sirvió la carpeta que se eligió).
    pub fn root_note(&self) -> Option<&str> {
        self.root_note.as_deref()
    }

    pub fn set_root_note(&mut self, note: Option<String>) {
        self.root_note = note;
    }

    /// ¿Se pidieron los ajustes? (una sola vez)
    pub fn take_settings_request(&mut self) -> bool {
        std::mem::take(&mut self.settings_requested)
    }

    /// La tarjeta a la que hay que dar el foco, si hay una pendiente.
    pub fn focus_target(&self) -> Option<ProjectId> {
        self.focus_target
    }

    /// El puesto con el foco en el último fotograma pintado.
    pub fn focused_stop(&self) -> Option<crate::keyboard::Stop> {
        self.focused_stop
    }

    /// El ajuste «Carpeta de proyectos…» avisa de que está trabajando.
    pub fn set_folder_busy(&mut self, busy: bool) {
        self.folder_busy = busy;
    }

    /// El almacén cambió de carpeta: lo que se sabía de la anterior ya no vale. La
    /// próxima visita vuelve a pedir la lista. Se conservan los avisos.
    pub fn reset_for_new_root(&mut self) {
        self.projects.clear();
        self.loaded = false;
        self.resume = None;
        self.flow = Flow::Idle;
        self.tags.clear();
        self.visiting = false;
        self.entering = false;
        self.entering_id = None;
        self.highlight = None;
        self.thumbs.clear();
        self.viewport = 0..0;
        self.view = ListView::Projects;
        self.confirm = None;
        self.export_ready = None;
        self.batches.clear();
        self.rename.cancel();
        self.focus_pending = true;
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// «+ Nuevo proyecto»: crea «Sin título N» y lo abre. `now` en segundos
    /// (reloj de Bevy, inyectable). `false` si no hizo nada: ya hay algo en
    /// marcha o es el mismo clic de hace nada (antirrebote).
    pub fn new_project(&mut self, now: f64, client: &mut StoreClientRes) -> bool {
        if self.is_busy() {
            return false;
        }
        if self.last_new_at.is_some_and(|t| now - t < NEW_DEBOUNCE_SECS) {
            return false;
        }
        self.last_new_at = Some(now);
        self.begin_create(client);
        true
    }

    /// Crea un proyecto vacío y lo abre (sin comprobar antirrebote: lo usa
    /// también «Proyecto nuevo» desde el editor).
    pub fn begin_create(&mut self, client: &mut StoreClientRes) {
        self.flow = Flow::Creating;
        self.flow_secs = 0.0;
        let req = client.submit(StoreRequest::Create { name: None });
        self.track(req, Tag::Create);
    }

    /// Abre un proyecto de la lista. `false` si no se puede (ya hay algo en
    /// marcha, está dañado o no existe).
    pub fn open_project(&mut self, id: ProjectId, client: &mut StoreClientRes) -> bool {
        if self.is_busy() {
            return false;
        }
        self.clear_import_notices();
        if let Some(p) = self.projects.iter().find(|p| p.meta.id == id) {
            if let Health::Damaged(reason) = &p.health {
                let text = format!(
                    "«{}» está dañado y no se puede abrir ({reason}).",
                    p.meta.name.as_str()
                );
                self.push_notice(Level::Error, text, None);
                return false;
            }
        }
        self.begin_open(id, client);
        true
    }

    fn begin_open(&mut self, id: ProjectId, client: &mut StoreClientRes) {
        self.flow = Flow::Opening(id);
        self.flow_secs = 0.0;
        let req = client.submit(StoreRequest::Acquire { id });
        self.track(req, Tag::Acquire { id });
    }

    /// «Importar…» se pulsó: lo atiende quien abre el selector de archivos.
    pub fn request_import_dialog(&mut self) {
        self.import_requested = true;
    }

    pub fn take_import_request(&mut self) -> bool {
        std::mem::take(&mut self.import_requested)
    }

    /// El resumen de la última importación terminada, una sola vez.
    pub fn take_import_report(&mut self) -> Option<String> {
        self.import_report.take()
    }

    /// Las alertas de los archivos que no se importaron (UNA lista por importación
    /// terminada, para un solo diálogo), una sola vez.
    pub fn take_import_alerts(&mut self) -> Vec<crate::import_alert::ImportAlert> {
        std::mem::take(&mut self.import_alerts)
    }

    /// Importa los archivos elegidos (PM-IMP-1): CADA UNO crea un proyecto nuevo y NO
    /// se abre; se destaca en la lista. Un `.origami` lo importa el almacén; FOLD,
    /// CP, SVG, PDF y PNG se convierten a documento y se guardan en un proyecto
    /// recién creado. Lo que falla no crea nada y se cuenta en UN solo aviso al final.
    ///
    /// Decodificar un PNG o un PDF grande cuesta decenas de milisegundos o más: NO se
    /// hace aquí (el hilo que pinta), sino en un hilo aparte; [`Self::poll_planned`]
    /// recoge lo que va terminando. Hay un tope de [`MAX_IMPORT_FILES`] archivos por
    /// lote; el resto se avisa (soltar 500 archivos por error no debe colgar nada).
    pub fn import_files(&mut self, files: Vec<IncomingFile>, client: &mut StoreClientRes) {
        self.import_batch(files, false, client);
    }

    /// Como [`Self::import_files`], con el origen resuelto por quien entrega el lote:
    /// `open_after` pide abrir el proyecto resultante al terminar si el lote es de UN
    /// archivo y crea UN proyecto (D5). Solo lo pide el lote de los argumentos de arranque.
    pub fn import_batch(
        &mut self,
        mut files: Vec<IncomingFile>,
        open_after: bool,
        client: &mut StoreClientRes,
    ) {
        if files.is_empty() {
            return;
        }
        if files.len() > MAX_IMPORT_FILES {
            let rest = files.len() - MAX_IMPORT_FILES;
            files.truncate(MAX_IMPORT_FILES);
            let text = format!(
                "Se importan solo los primeros {MAX_IMPORT_FILES} archivos de cada vez; \
                 {rest} no se importaron. Vuelve a elegirlos para importar el resto."
            );
            self.push_notice(Level::Warning, text, None);
        }
        let batch_id = self.next_batch;
        self.next_batch += 1;
        self.batches.insert(
            batch_id,
            ImportBatch {
                pending: files.len(),
                files: files.len(),
                open_after,
                ..Default::default()
            },
        );
        let mut jobs = Vec::new();
        for file in files {
            let IncomingFile { name, bytes } = file;
            match bytes {
                Ok(bytes) => jobs.push((name, bytes)),
                Err(why) => self.import_failed(batch_id, name, why),
            }
        }
        if self.planner.inline {
            for (name, bytes) in jobs {
                let planned = plan_one(batch_id, name, bytes);
                self.on_planned(planned, client);
            }
        } else if !jobs.is_empty() {
            let tx = self.planner.tx.clone();
            std::thread::spawn(move || {
                for (name, bytes) in jobs {
                    // Si la aplicación ya cerró, nadie escucha: no es un error.
                    if tx.send(plan_one(batch_id, name, bytes)).is_err() {
                        break;
                    }
                }
            });
        }
        self.import_finished_if_done(batch_id);
    }

    /// Un patrón ya convertido (una imagen reconstruida): crea su proyecto, como cualquier
    /// importación, destacado en la lista.
    pub(crate) fn import_pattern(
        &mut self,
        name: String,
        pattern: Result<crate::file_io::PatternImport, String>,
        client: &mut StoreClientRes,
    ) {
        let batch = self.next_batch;
        self.next_batch += 1;
        self.batches.insert(batch, ImportBatch { pending: 1, files: 1, ..Default::default() });
        match pattern {
            Ok(pattern) => {
                let req = client.submit(StoreRequest::Create { name: file_stem(&name) });
                self.track(req, Tag::ImportCreate { batch, name, pattern: Box::new(pattern) });
            }
            Err(why) => self.import_failed(batch, name, why),
        }
        self.import_finished_if_done(batch);
    }

    /// Abre el proyecto que dejó listo una importación del arranque, en cuanto la
    /// pantalla puede (no hay otro «crear / abrir» en marcha).
    pub fn open_after_import_if_ready(&mut self, client: &mut StoreClientRes) {
        let Some(id) = self.open_after_import else { return };
        if self.is_busy() {
            return;
        }
        self.open_after_import = None;
        self.open_project(id, client);
    }

    /// Recoge lo que el hilo de decodificación ya terminó y lo pasa al almacén.
    pub fn poll_planned(&mut self, client: &mut StoreClientRes) {
        let ready: Vec<Planned> = match self.planner.rx.lock() {
            Ok(rx) => rx.try_iter().collect(),
            Err(_) => return,
        };
        for planned in ready {
            self.on_planned(planned, client);
        }
    }

    fn on_planned(&mut self, planned: Planned, client: &mut StoreClientRes) {
        use crate::file_io::IncomingPlan;
        let Planned { batch, name, result } = planned;
        match result {
            Ok((IncomingPlan::Project, bytes)) => {
                let suggested = file_stem(&name).unwrap_or_else(|| "Proyecto".to_string());
                let req = client.submit(StoreRequest::Import { bytes, suggested });
                self.track(req, Tag::ImportProject { batch, name });
            }
            Ok((IncomingPlan::Pattern(mut pattern), _)) => {
                if let (Some(offer), Some(b)) = (pattern.offer.take(), self.batches.get_mut(&batch))
                {
                    b.alerts.push(*offer);
                }
                let req = client.submit(StoreRequest::Create { name: file_stem(&name) });
                self.track(req, Tag::ImportCreate { batch, name, pattern });
            }
            Err(why) => self.import_rejected(batch, name, why),
        }
        self.import_finished_if_done(batch);
    }

    /// Cuántos archivos de una importación están todavía en marcha.
    pub fn importing(&self) -> usize {
        self.batches.values().map(|b| b.pending).sum()
    }

    /// «Importando N archivos…» mientras hay alguno en marcha.
    pub fn importing_text(&self) -> Option<String> {
        match self.importing() {
            0 => None,
            1 => Some("Importando 1 archivo…".to_string()),
            n => Some(format!("Importando {n} archivos…")),
        }
    }

    /// Decodifica en un hilo aparte (lo normal en la app). Las pruebas síncronas usan
    /// el modo en línea; las del hilo lo piden con esto.
    pub fn use_planning_thread(&mut self) {
        self.planner.inline = false;
    }

    /// Un archivo que no entró por lo que SU CONTENIDO es: si es una alerta (tipo no
    /// soportado o vetado) además del aviso va al diálogo; una malformación solo al aviso.
    fn import_rejected(
        &mut self,
        batch: u64,
        name: String,
        why: crate::import_alert::ImportFailure,
    ) {
        use crate::import_alert::ImportFailure;
        if let (ImportFailure::Alert(alert), Some(b)) = (&why, self.batches.get_mut(&batch)) {
            b.alerts.push((**alert).clone().with_file(&name).for_list());
        }
        self.import_failed(batch, name, why.to_string());
    }

    fn import_failed(&mut self, batch: u64, name: String, why: String) {
        if let Some(b) = self.batches.get_mut(&batch) {
            b.failed.push((name, why));
            b.pending = b.pending.saturating_sub(1);
        }
    }

    fn import_created(&mut self, batch: u64, id: ProjectId, name: String, note: Option<String>) {
        if let Some(b) = self.batches.get_mut(&batch) {
            if let Some(note) = note {
                b.notes.push((name.clone(), note));
            }
            b.created.push((id, name));
            b.pending = b.pending.saturating_sub(1);
        }
    }

    /// Si ya terminaron todos los archivos del lote, avisa (una vez) y refresca la lista.
    fn import_finished_if_done(&mut self, batch: u64) {
        if self.batches.get(&batch).is_none_or(|b| b.pending > 0) {
            return;
        }
        let Some(done) = self.batches.remove(&batch) else { return };
        let open_it = done.open_after && decide_abrir_tras_importar(done.files, done.created.len());
        if let (true, Some((id, _))) = (open_it, done.created.first()) {
            self.open_after_import = Some(*id);
        }
        self.import_alerts.extend(done.alerts.iter().cloned());
        if let Some((last, _)) = done.created.last() {
            self.highlight = Some(*last);
            self.list_stale = true; // la lista se vuelve a pedir
        }
        // Lo que se dice, en orden. (No se lee de `notices`: ese buzón tiene tope y
        // agrupa repetidos, así que sus posiciones no son estables.)
        let mut said: Vec<(Level, String, Option<ProjectId>)> = Vec::new();
        match done.created.as_slice() {
            [] => {}
            [(id, name)] if open_it => said.push((
                Level::Info,
                format!("Se importó una copia de «{name}» en tu carpeta de proyectos."),
                Some(*id),
            )),
            [(id, name)] => said.push((Level::Info, format!("Se importó «{name}»."), Some(*id))),
            many => {
                said.push((Level::Info, format!("Se importaron {} proyectos.", many.len()), None))
            }
        }
        for (name, note) in &done.notes {
            said.push((Level::Warning, format!("«{name}»: {note}"), None));
        }
        if !done.failed.is_empty() {
            let detail: Vec<String> =
                done.failed.iter().map(|(name, why)| format!("«{name}» ({why})")).collect();
            let text = if done.failed.len() == 1 {
                format!("No se pudo importar {}.", detail[0])
            } else {
                format!("No se pudieron importar {} archivos: {}.", detail.len(), detail.join("; "))
            };
            said.push((Level::Error, text, None));
        }
        // El mismo resumen, para quien no pinta los avisos de la lista (el editor).
        let texts: Vec<&str> = said.iter().map(|(_, text, _)| text.as_str()).collect();
        let report = (!texts.is_empty()).then(|| texts.join(" "));
        // Si el lote abre SU proyecto, el resumen viaja con la apertura (el editor aun no es
        // la pantalla activa, y reiniciar la sesion lo borraria): no sale por el canal de
        // los arrastres. Con varios archivos nada se abre y no se filtra al editor.
        match (open_it, done.created.first(), report) {
            (true, Some((id, _)), Some(text)) => self.report_after_open = Some((*id, text)),
            (_, _, report) => self.import_report = report,
        }
        self.clear_import_notices();
        for (level, text, open) in said {
            self.push_notice(level, text, open);
            if let Some(last) = self.notices.last_mut() {
                last.from_import = true;
            }
        }
    }

    /// Ofrece un autoguardado antiguo al almacén (PM-MIG-1).
    pub fn submit_migration(
        &mut self,
        client: &mut StoreClientRes,
        origin: String,
        bytes: Vec<u8>,
    ) {
        let req = client.submit(StoreRequest::MigrateLegacy { origin, bytes });
        self.track(req, Tag::Migrate);
    }

    fn fail(&mut self, summary: &str, error: &StoreError) {
        // Si no se pudo abrir, el resumen ya esta en los avisos de la lista.
        self.report_after_open = None;
        self.flow = Flow::Idle;
        self.push_failure(summary, error);
        // «No existe»: la lista que se enseña está vieja (otra ventana lo borró).
        if matches!(error, StoreError::NotFound) {
            self.list_stale = true;
        }
    }

    /// Aplica una respuesta del almacén. Devuelve el proyecto cuando ya está
    /// leído y toca entrar en el editor. Las respuestas que no son nuestras
    /// (guardados de la sesión, etc.) se ignoran.
    pub fn on_reply(
        &mut self,
        envelope: &StoreEnvelope,
        client: &mut StoreClientRes,
    ) -> Option<PendingOpen> {
        // Un fallo del trabajo en segundo plano (el `init` del almacén al arrancar): no
        // lo pidió nadie, así que nadie más lo contaría.
        if envelope.id == ReqId::BACKGROUND {
            if let Err(e) = &envelope.result {
                self.push_failure("El almacén de proyectos tuvo un problema al arrancar.", e);
            }
            return None;
        }
        let tag = self.tags.remove(&envelope.id)?;
        match (tag, &envelope.result) {
            (Tag::List, Ok(StoreReply::Listed(list))) => {
                self.projects = list.clone();
                let alive: std::collections::HashSet<_> = list.iter().map(|p| p.meta.id).collect();
                self.thumbs.retain(|id, _| alive.contains(id));
                self.loaded = true;
                self.load_failed = false;
            }
            (Tag::List, Err(e)) => {
                self.load_failed = !self.loaded;
                self.push_failure("No se pudo leer tu lista de proyectos.", e);
            }
            (Tag::Session, Ok(StoreReply::Session(state))) => self.resume = state.active,
            (Tag::Prefs, Ok(StoreReply::Prefs(prefs))) => {
                self.durability_ack = Some(prefs.durability_ack);
                self.order = crate::projects_view::SortOrder::from_pref(prefs.sort.as_deref());
            }
            (Tag::Thumb { id, stamp }, Ok(StoreReply::Thumbnail(thumb))) => {
                self.thumb_arrived(id, stamp, thumb.clone());
            }
            // Es una caché: sin miniatura se pinta el papel, nunca un error.
            (Tag::Thumb { id, stamp }, Err(_)) => self.thumb_arrived(id, stamp, None),
            // Guardar o leer las preferencias nunca es un error para el usuario.
            (Tag::Prefs | Tag::SetSort | Tag::AckDurability, _) => {}
            (Tag::Create, Ok(StoreReply::Created(meta))) => {
                self.highlight = Some(meta.id);
                self.begin_open(meta.id, client);
            }
            (Tag::Abandoned(inner), result) => self.on_late_reply(*inner, result, client),
            (Tag::Create, Err(e)) => self.fail("No se pudo crear el proyecto.", e),
            (Tag::Acquire { id }, Ok(StoreReply::Acquired)) => {
                let req = client.submit(StoreRequest::Open { id });
                self.track(req, Tag::Open { id, writable: true });
            }
            (Tag::Acquire { id }, Err(StoreError::Locked { .. })) => {
                // Otra ventana lo está editando: se abre para MIRAR.
                let req = client.submit(StoreRequest::Open { id });
                self.track(req, Tag::Open { id, writable: false });
            }
            (Tag::Acquire { .. }, Err(e)) => {
                self.fail("No se pudo abrir el proyecto.", e);
            }
            (Tag::Open { id, writable }, Ok(StoreReply::Opened(opened))) => {
                if writable {
                    // Para «Reanudar» si la aplicación se cierra de golpe.
                    client.submit(StoreRequest::SetSession { active: Some(id) });
                }
                self.flow = Flow::Idle;
                self.entering = true;
                self.entering_id = writable.then_some(id);
                // El aviso de solo lectura va PRIMERO: limita lo que se puede hacer.
                let read_only = (!writable).then(|| {
                    "Este proyecto está abierto en otra ventana. Estás en modo solo lectura."
                        .to_string()
                });
                // El resumen de la importacion de arranque (se consume SIEMPRE; solo vale si
                // es de este proyecto).
                let report = self.report_after_open.take().filter(|(rid, _)| *rid == id);
                let message = match (read_only, report) {
                    (Some(a), Some((_, b))) => Some(format!("{a} {b}")),
                    (Some(a), None) => Some(a),
                    (None, report) => report.map(|(_, b)| b),
                };
                return Some(PendingOpen {
                    id,
                    name: opened.meta.name.as_str().to_string(),
                    writable,
                    fingerprint: opened.fingerprint,
                    document: opened.file.document.clone(),
                    view: opened.file.view,
                    message,
                });
            }
            (Tag::Open { id, writable }, Err(e)) => {
                if writable {
                    client.submit(StoreRequest::Release { id });
                }
                self.fail("No se pudo abrir el proyecto.", e);
            }
            (Tag::ImportProject { batch, .. }, Ok(StoreReply::Imported(meta))) => {
                self.import_created(batch, meta.id, meta.name.as_str().to_string(), None);
                self.import_finished_if_done(batch);
            }
            (Tag::ImportProject { batch, name }, Err(e)) => {
                self.import_failed(batch, name, e.to_string());
                self.import_finished_if_done(batch);
            }
            (Tag::ImportCreate { batch, name, pattern }, Ok(StoreReply::Created(meta))) => {
                let crate::file_io::PatternImport { document, view, note, offer: _ } = *pattern;
                let id = meta.id;
                let req = client.submit(StoreRequest::Save {
                    id,
                    document: Box::new(document),
                    view,
                    expected: None,
                    thumb: project_store::ThumbPolicy::regenerate(),
                });
                self.track(req, Tag::ImportSave { batch, name, id, note });
            }
            (Tag::ImportCreate { batch, name, .. }, Err(e)) => {
                self.import_failed(batch, name, e.to_string());
                self.import_finished_if_done(batch);
            }
            (Tag::ImportSave { batch, name, id, note }, Ok(StoreReply::Saved(_))) => {
                self.import_created(batch, id, name, note);
                self.import_finished_if_done(batch);
            }
            (Tag::ImportSave { batch, name, id, .. }, Err(e)) => {
                // Quedó un proyecto vacío sin su contenido: no se deja (a la papelera y
                // fuera). Nada de un import fallido debe quedarse en la lista.
                client.submit(StoreRequest::Trash { id });
                client.submit(StoreRequest::Purge { id });
                self.import_failed(batch, name, e.to_string());
                self.import_finished_if_done(batch);
            }
            (Tag::Migrate, Ok(StoreReply::Migrated(outcome))) => self.on_migrated(outcome),
            (Tag::Migrate, Err(e)) => {
                self.push_notice(
                    Level::Warning,
                    format!("No se pudo recuperar tu copia automática anterior: {e}"),
                    None,
                );
            }
            (Tag::Trash { id, name }, Ok(StoreReply::Trashed(meta))) => {
                // Si la tarjeta eliminada tenía el foco, el teclado no se queda en el
                // aire: pasa a la que ocupa su lugar (o a «+ Nuevo proyecto»).
                let had_focus = self.focused == Some(id);
                let before: Vec<ProjectId> =
                    self.cards(UtcMillis(0)).iter().map(|c| c.id).collect();
                self.replace_meta(meta);
                if had_focus {
                    let after: Vec<ProjectId> =
                        self.cards(UtcMillis(0)).iter().map(|c| c.id).collect();
                    let removed = before.iter().position(|c| *c == id).unwrap_or(0);
                    match crate::keyboard::neighbor_after_removal(removed, after.len()) {
                        Some(i) => self.focus_target = Some(after[i]),
                        None => self.focus_pending = true,
                    }
                }
                if self.resume == Some(id) {
                    self.resume = None;
                }
                self.toasts.push_undo(format!("Se eliminó «{name}»."), id);
            }
            (Tag::Trash { name, .. }, Err(e)) => {
                self.push_failure(format!("No se pudo eliminar «{name}»."), e);
            }
            (Tag::Restore { .. }, Ok(StoreReply::Restored(meta))) => self.replace_meta(meta),
            (Tag::Restore { name }, Err(StoreError::NotFound)) => {
                // «Deshacer» tarde: otra ventana (o el plazo de la papelera) ya lo purgó.
                self.push_notice(
                    Level::Warning,
                    format!(
                        "«{name}» ya no está en la papelera: se eliminó para siempre y no se \
                         puede restaurar."
                    ),
                    None,
                );
                self.list_stale = true;
            }
            (Tag::Restore { name }, Err(e)) => {
                self.push_failure(format!("No se pudo restaurar «{name}»."), e);
            }
            (Tag::Purge { id }, Ok(StoreReply::Purged)) => {
                self.projects.retain(|p| p.meta.id != id);
            }
            (Tag::Purge { id }, Err(e)) => {
                let name = self.name_of(id).unwrap_or_else(|| "el proyecto".to_string());
                self.push_failure(format!("No se pudo eliminar «{name}» para siempre."), e);
            }
            // Lo vencido ya se purgó (o no se pudo: da igual): se relee la lista.
            (Tag::PurgeExpired, _) => {
                let req = client.submit(StoreRequest::List);
                self.track(req, Tag::List);
            }
            (Tag::Rename { .. }, Ok(StoreReply::Renamed(meta))) => self.replace_meta(meta),
            (Tag::Rename { id }, Err(e)) => {
                let name = self.name_of(id).unwrap_or_else(|| "el proyecto".to_string());
                self.push_failure(format!("No se pudo renombrar «{name}»."), e);
            }
            (Tag::Export { name }, Ok(StoreReply::Exported(bytes))) => {
                self.export_ready =
                    Some((crate::project_session::export_file_name(&name), bytes.clone()));
            }
            (Tag::Export { name }, Err(e)) => {
                self.push_failure(format!("No se pudo exportar «{name}»."), e);
            }
            // Una respuesta de otro tipo para esa petición no existe.
            _ => {}
        }
        None
    }

    /// La respuesta de un «crear / abrir» al que ya no se esperaba (L19d). Nunca cambia de
    /// pantalla ni toca la sesión; solo suelta el bloqueo propio que pudiera traer:
    /// `Acquired`, o un `Opened`/error de una apertura escribible. Un `Created` no lo
    /// toma, pero deja vieja la lista. El bloqueo es UNO por proyecto y ventana
    /// (`acquire` es idempotente): si el usuario ya reabrió ese mismo proyecto, o lo tiene
    /// entregado, es el de ESE flujo y no se suelta.
    fn on_late_reply(
        &mut self,
        tag: Tag,
        result: &Result<StoreReply, StoreError>,
        client: &mut StoreClientRes,
    ) {
        let held = match (tag, result) {
            (Tag::Create, Ok(StoreReply::Created(_))) => {
                self.list_stale = true;
                None
            }
            (Tag::Acquire { id }, Ok(StoreReply::Acquired)) => Some(id),
            (Tag::Open { id, writable: true }, _) => Some(id),
            _ => None,
        };
        let Some(id) = held else { return };
        let reused = self.flow == Flow::Opening(id) || self.entering_id == Some(id);
        if !reused {
            client.submit(StoreRequest::Release { id });
        }
    }

    fn on_migrated(&mut self, outcome: &MigrationOutcome) {
        match outcome {
            MigrationOutcome::Migrated(meta) => {
                self.highlight = Some(meta.id);
                // La lista ya pedida no lo trae: se vuelve a pedir (sin re-entrar).
                self.list_stale = true;
                let text =
                    format!("Se recuperó tu trabajo anterior como «{}».", meta.name.as_str());
                self.push_notice(Level::Info, text, Some(meta.id));
            }
            MigrationOutcome::Damaged(_) => {
                self.push_notice(
                    Level::Warning,
                    "Se encontró una copia automática dañada y se conservó sin tocar.",
                    None,
                );
            }
            // Ya recuperado antes, o sin nada dentro: sin aviso.
            MigrationOutcome::AlreadyMigrated | MigrationOutcome::Empty => {}
        }
    }

    // ---- Papelera (T15.2 / T15.3) ----

    pub fn view(&self) -> ListView {
        self.view
    }

    fn name_of(&self, id: ProjectId) -> Option<String> {
        self.projects.iter().find(|p| p.meta.id == id).map(|p| p.meta.name.as_str().to_string())
    }

    /// Pone al día la ficha de un proyecto con la que devolvió el almacén.
    fn replace_meta(&mut self, meta: &project_store::ProjectMeta) {
        if let Some(p) = self.projects.iter_mut().find(|p| p.meta.id == meta.id) {
            p.meta = meta.clone();
        }
    }

    /// Eliminar SIN diálogo: el proyecto va a la papelera y un aviso ofrece
    /// «Deshacer» (PM-DEL-1). `false` si no hizo nada.
    pub fn delete_project(&mut self, id: ProjectId, client: &mut StoreClientRes) -> bool {
        // El proyecto que se está abriendo no se puede mandar a la papelera a la vez.
        if self.flow == Flow::Opening(id) {
            return false;
        }
        let name = self.name_of(id).unwrap_or_else(|| "el proyecto".to_string());
        let req = client.submit(StoreRequest::Trash { id });
        self.track(req, Tag::Trash { id, name });
        true
    }

    /// Sacar un proyecto de la papelera.
    pub fn restore_project(&mut self, id: ProjectId, client: &mut StoreClientRes) {
        let name = self.name_of(id).unwrap_or_else(|| "el proyecto".to_string());
        let req = client.submit(StoreRequest::Restore { id });
        self.track(req, Tag::Restore { name });
    }

    /// Se pulsó el botón de un aviso («Deshacer»): restaura UNA vez.
    pub fn press_toast(&mut self, toast: u64, client: &mut StoreClientRes) {
        if let Some(crate::toasts::ToastAction::Undo(id)) = self.toasts.press_action(toast) {
            self.restore_project(id, client);
        }
    }

    /// Un botón del aviso de actualización: consume el aviso y deja la petición para quien toca
    /// el sistema. Un aviso ya caducado, de otra clase o en un estado donde ese botón no existe
    /// (p. ej. «Cancelar» sobre un aviso que no es una descarga) no hace nada y no se pierde.
    fn press_update_toast(&mut self, toast: u64, button: UpdateButton) {
        use crate::toasts::{ToastAction as Action, UpdateRequest as Request};
        let Some(action) =
            self.toasts.items().iter().find(|t| t.id == toast).and_then(|t| t.action.clone())
        else {
            return;
        };
        let request = match (button, action) {
            (UpdateButton::Open, Action::Update { page: Some(page), .. })
            | (UpdateButton::Open, Action::UpdateFailed { page: Some(page), .. }) => {
                Request::OpenRelease(page)
            }
            (UpdateButton::Dismiss, Action::Update { tag, .. }) => Request::Dismiss(tag),
            // «Actualizar ahora» solo si el aviso lo ofrecia; «Reintentar» siempre.
            (UpdateButton::Install, Action::Update { tag, install: true, .. })
            | (UpdateButton::Install, Action::UpdateFailed { tag, .. }) => Request::Install(tag),
            (UpdateButton::Cancel, Action::UpdateProgress { tag, .. }) => Request::Cancel(tag),
            _ => return,
        };
        self.toasts.press_action(toast);
        self.update_requests.push(request);
    }

    /// Las peticiones de los botones del aviso de actualización, una sola vez.
    pub fn take_update_requests(&mut self) -> Vec<crate::toasts::UpdateRequest> {
        std::mem::take(&mut self.update_requests)
    }

    /// Abre la vista «Papelera»: primero purga lo vencido y luego relee la lista.
    pub fn show_trash(&mut self, client: &mut StoreClientRes) {
        self.view = ListView::Trash;
        self.confirm = None;
        let req = client.submit(StoreRequest::PurgeExpired);
        self.track(req, Tag::PurgeExpired);
    }

    pub fn show_projects(&mut self) {
        self.view = ListView::Projects;
        self.confirm = None;
    }

    // ---- Renombrado en línea (T15.4) ----

    /// Empieza a editar el nombre de una tarjeta (F2, doble clic, menú «⋯»). Solo
    /// proyectos activos y sanos.
    pub fn begin_rename(&mut self, id: ProjectId) -> bool {
        let current = self
            .projects
            .iter()
            .find(|p| p.meta.id == id && p.meta.trashed_at.is_none() && p.health == Health::Ok)
            .map(|p| p.meta.name.as_str().to_string());
        let Some(current) = current else { return false };
        self.rename.begin(id, &current);
        self.rename_focus_pending = true;
        true
    }

    pub fn renaming(&self, id: ProjectId) -> bool {
        self.rename.editing(id)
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

    /// Enter o perder el foco: confirma (UNA llamada a `rename`, ninguna si no cambia).
    pub fn confirm_rename(&mut self, client: &mut StoreClientRes) {
        use crate::rename::RenameOutcome;
        match self.rename.confirm() {
            RenameOutcome::Rename { id, name } => {
                let req = client.submit(StoreRequest::Rename { id, name });
                self.track(req, Tag::Rename { id });
            }
            RenameOutcome::Reverted { notice } => self.push_notice(Level::Warning, notice, None),
            RenameOutcome::Nothing | RenameOutcome::Unchanged => {}
        }
    }

    /// Escape.
    pub fn cancel_rename(&mut self) {
        self.rename.cancel();
    }

    // ---- Búsqueda y orden (T16.1 / T16.2) ----

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, text: &str) {
        self.query = text.to_string();
    }

    pub fn order(&self) -> crate::projects_view::SortOrder {
        self.order
    }

    /// Cambia el orden y lo guarda en `prefs.json`. Que no se pueda guardar NO es un
    /// error: el orden vale igual hasta cerrar.
    pub fn set_order(
        &mut self,
        order: crate::projects_view::SortOrder,
        client: &mut StoreClientRes,
    ) {
        self.order = order;
        let req = client.submit(StoreRequest::SetSort { sort: order.as_pref().to_string() });
        self.track(req, Tag::SetSort);
    }

    /// Lo que se dice en lugar de la lista cuando no hay tarjetas que enseñar.
    pub fn list_message(&self) -> Option<String> {
        if !self.loaded || !self.cards(UtcMillis(0)).is_empty() {
            return None;
        }
        let any_active = self.projects.iter().any(|p| p.meta.trashed_at.is_none());
        Some(if any_active {
            crate::projects_view::no_results_message(&self.query)
        } else {
            "Aún no tienes proyectos".to_string()
        })
    }

    // ---- Miniaturas perezosas (T16.3) ----

    /// El pintado anota qué tarjetas (por posición en la lista) hay que tener
    /// listas: lo visible más una pantalla de margen.
    pub fn set_viewport(&mut self, range: std::ops::Range<usize>) {
        self.viewport = range;
    }

    /// Pide la miniatura de las tarjetas del recorte que aún no la tienen (o cuya
    /// miniatura quedó vieja). Devuelve cuántas pidió. Además marca como «usadas» las
    /// del recorte y expulsa las menos recientes si se pasa del tope de memoria.
    pub fn request_thumbs(&mut self, client: &mut StoreClientRes) -> usize {
        let cards = self.cards(UtcMillis(0));
        let end = self.viewport.end.min(cards.len());
        let start = self.viewport.start.min(end);
        self.thumb_tick += 1;
        let mut wanted = Vec::new();
        for card in &cards[start..end] {
            if let Some(slot) = self.thumbs.get_mut(&card.id) {
                slot.used = self.thumb_tick;
            }
            let Some(p) = self.projects.iter().find(|p| p.meta.id == card.id) else { continue };
            if p.health != Health::Ok {
                continue;
            }
            let stamp = p.meta.modified_at;
            // Ya hay (o se espera) una miniatura de ESTA versión del proyecto.
            if self.thumbs.get(&card.id).is_some_and(|slot| slot.stamp == stamp) {
                continue;
            }
            wanted.push((card.id, stamp));
        }
        for (id, stamp) in &wanted {
            let req = client.submit(StoreRequest::Thumbnail { id: *id });
            self.track(req, Tag::Thumb { id: *id, stamp: *stamp });
            self.thumbs.insert(
                *id,
                ThumbSlot { stamp: *stamp, used: self.thumb_tick, state: ThumbState::Pending },
            );
        }
        let visible: std::collections::HashSet<ProjectId> =
            cards[start..end].iter().map(|c| c.id).collect();
        self.evict_thumbs(&visible);
        wanted.len()
    }

    /// Suelta los huecos de miniatura menos recientes (su textura y su copia de CPU)
    /// hasta caber en [`MAX_THUMB_SLOTS`]. Los `keep` (el recorte visible) no se tocan.
    /// Una miniatura expulsada vuelve a pedirse al volver a verse (viene del disco).
    fn evict_thumbs(&mut self, keep: &std::collections::HashSet<ProjectId>) {
        while self.thumbs.len() > MAX_THUMB_SLOTS {
            let oldest = self
                .thumbs
                .iter()
                .filter(|(id, _)| !keep.contains(id))
                .min_by_key(|(_, slot)| slot.used)
                .map(|(id, _)| *id);
            match oldest {
                Some(id) => {
                    self.thumbs.remove(&id);
                }
                None => break,
            }
        }
    }

    /// Cuántos huecos de miniatura se retienen ahora mismo.
    pub fn thumb_slots(&self) -> usize {
        self.thumbs.len()
    }

    /// Bytes de píxeles que se guardan en CPU esperando su subida a la GPU.
    pub fn thumb_cpu_bytes(&self) -> usize {
        self.thumbs
            .values()
            .map(|s| match &s.state {
                ThumbState::Ready { thumb, .. } => thumb.rgba.len(),
                _ => 0,
            })
            .sum()
    }

    /// La miniatura de un proyecto, si ya llegó y existe.
    pub fn thumb_image(&self, id: ProjectId) -> Option<&project_store::Thumb> {
        match self.thumbs.get(&id).map(|s| &s.state) {
            Some(ThumbState::Ready { thumb, .. }) => Some(thumb),
            _ => None,
        }
    }

    /// ¿Se está esperando su miniatura?
    pub fn thumb_pending(&self, id: ProjectId) -> bool {
        matches!(self.thumbs.get(&id).map(|s| &s.state), Some(ThumbState::Pending))
    }

    /// La textura ya subida a la GPU (la sube el pintado, una vez).
    pub fn thumb_texture(&self, id: ProjectId) -> Option<&egui::TextureHandle> {
        match self.thumbs.get(&id).map(|s| &s.state) {
            Some(ThumbState::Ready { texture, .. }) => texture.as_ref(),
            _ => None,
        }
    }

    /// Guarda la textura ya subida y SUELTA la copia de píxeles de CPU: en la GPU ya
    /// está, y 2000 proyectos × 256 KB de RGBA no deben quedarse en memoria. Se
    /// conserva el tamaño (para pintarla con su proporción).
    pub fn set_thumb_texture(&mut self, id: ProjectId, handle: egui::TextureHandle) {
        if let Some(ThumbSlot { state: ThumbState::Ready { thumb, texture }, .. }) =
            self.thumbs.get_mut(&id)
        {
            *texture = Some(handle);
            thumb.rgba = Vec::new();
        }
    }

    /// Llegó (o falló) la miniatura pedida con esa fecha. Si mientras tanto se pidió
    /// otra más nueva, esta respuesta ya no vale.
    fn thumb_arrived(
        &mut self,
        id: ProjectId,
        stamp: UtcMillis,
        thumb: Option<project_store::Thumb>,
    ) {
        let Some(slot) = self.thumbs.get_mut(&id).filter(|s| s.stamp == stamp) else { return };
        slot.state = match thumb {
            Some(thumb) => ThumbState::Ready { thumb, texture: None },
            None => ThumbState::Paper,
        };
    }

    /// `durability_ack` de `prefs.json` (T21.4): `None` mientras no se hayan leído.
    pub fn durability_ack(&self) -> Option<bool> {
        self.durability_ack
    }

    /// El usuario pulsó «Entendido»: desaparece el aviso y se guarda para siempre.
    pub fn ack_durability(&mut self, client: &mut StoreClientRes) {
        self.durability_ack = Some(true);
        let req = client.submit(StoreRequest::AckDurability);
        self.track(req, Tag::AckDurability);
    }

    /// Cuántos proyectos activos hay (la papelera no cuenta).
    pub fn active_project_count(&self) -> usize {
        self.projects.iter().filter(|p| p.meta.trashed_at.is_none()).count()
    }

    /// Empieza «Exportar todo»: una descarga por proyecto activo (también los dañados,
    /// en bruto), escalonadas por [`Self::tick_export_all`]. `false` si ya estaba en
    /// marcha o no hay nada que exportar.
    pub fn begin_export_all(&mut self) -> bool {
        if self.export_all.is_running() {
            return false;
        }
        let ids: Vec<ProjectId> = sorted_projects(&self.projects, self.order)
            .into_iter()
            .filter(|p| p.meta.trashed_at.is_none())
            .map(|p| p.meta.id)
            .collect();
        if ids.is_empty() {
            return false;
        }
        self.export_all = crate::web_durability::ExportAll::new(ids);
        true
    }

    pub fn export_all_running(&self) -> bool {
        self.export_all.is_running()
    }

    /// Cuántos faltan por pedir.
    pub fn export_all_pending(&self) -> usize {
        self.export_all.remaining()
    }

    /// Pide la siguiente exportación si ya toca (`now_ms` en milisegundos).
    pub fn tick_export_all(&mut self, now_ms: i64, client: &mut StoreClientRes) {
        if let Some(id) = self.export_all.next(now_ms) {
            self.export_project(id, client);
        }
    }

    /// Cuántos proyectos hay en la papelera.
    pub fn trash_count(&self) -> usize {
        self.projects.iter().filter(|p| p.meta.trashed_at.is_some()).count()
    }

    pub fn trash_rows(&self, now: UtcMillis) -> Vec<crate::projects_view::TrashRow> {
        crate::projects_view::trash_rows(&self.projects, now)
    }

    /// Pide los bytes de un proyecto (activo o de la papelera) para exportarlo.
    pub fn export_project(&mut self, id: ProjectId, client: &mut StoreClientRes) {
        let name = self.name_of(id).unwrap_or_else(|| "proyecto".to_string());
        let req = client.submit(StoreRequest::Export { id });
        self.track(req, Tag::Export { name });
    }

    /// El `.origami` ya leído, listo para «Guardar como…»: nombre de archivo y bytes.
    pub fn take_export(&mut self) -> Option<(String, Vec<u8>)> {
        self.export_ready.take()
    }

    fn is_trashed(&self, id: ProjectId) -> bool {
        self.projects.iter().any(|p| p.meta.id == id && p.meta.trashed_at.is_some())
    }

    /// «Eliminar definitivamente»: pide confirmación, no borra todavía.
    pub fn ask_purge(&mut self, id: ProjectId) {
        if !self.is_trashed(id) {
            return;
        }
        if let Some(name) = self.name_of(id) {
            let elsewhere = self.projects.iter().any(|p| p.meta.id == id && p.locked_elsewhere);
            self.confirm = Some(Confirm::Purge { id, name, elsewhere });
        }
    }

    /// «Vaciar la papelera»: pide confirmación, no borra todavía.
    pub fn ask_empty_trash(&mut self) {
        let trashed = || self.projects.iter().filter(|p| p.meta.trashed_at.is_some());
        let count = trashed().count();
        let elsewhere = trashed().filter(|p| p.locked_elsewhere).count();
        if count > 0 {
            self.confirm = Some(Confirm::EmptyTrash { count, elsewhere });
        }
    }

    pub fn confirming(&self) -> Option<&Confirm> {
        self.confirm.as_ref()
    }

    pub fn confirm_no(&mut self) {
        self.confirm = None;
    }

    /// El usuario confirmó: ejecuta lo preguntado.
    pub fn confirm_yes(&mut self, client: &mut StoreClientRes) {
        let ids: Vec<ProjectId> = match self.confirm.take() {
            Some(Confirm::Purge { id, .. }) => vec![id],
            Some(Confirm::EmptyTrash { .. }) => self
                .projects
                .iter()
                .filter(|p| p.meta.trashed_at.is_some())
                .map(|p| p.meta.id)
                .collect(),
            None => return,
        };
        for id in ids {
            let req = client.submit(StoreRequest::Purge { id });
            self.track(req, Tag::Purge { id });
        }
    }

    /// El pintado anota qué tarjeta tiene el foco (para que Supr y F2 sepan sobre cuál).
    pub fn focus_card(&mut self, id: Option<ProjectId>) {
        self.focused = id;
    }

    pub fn focused_card(&self) -> Option<ProjectId> {
        self.focused
    }

    /// El pintado anota qué avisos tienen el cursor o el foco encima.
    pub fn hold_toasts(&mut self, ids: Vec<u64>) {
        self.toasts_held = ids;
    }

    /// Hace correr el tiempo de los avisos (los retenidos no gastan). La retención
    /// vale para UN fotograma: el pintado la vuelve a anotar en cada uno.
    pub fn tick_toasts(&mut self, dt: f32) {
        let held = std::mem::take(&mut self.toasts_held);
        self.toasts.tick(dt, &held);
    }

    /// Ejecuta una petición del usuario.
    pub fn apply_intent(&mut self, intent: Intent, now: f64, client: &mut StoreClientRes) {
        match intent {
            Intent::New => {
                self.new_project(now, client);
            }
            Intent::Import => self.request_import_dialog(),
            Intent::Open(id) => {
                self.open_project(id, client);
            }
            Intent::DismissNotice(i) => self.dismiss_notice(i),
            Intent::Delete(id) => {
                self.delete_project(id, client);
            }
            Intent::Restore(id) => self.restore_project(id, client),
            Intent::Export(id) => self.export_project(id, client),
            Intent::UndoToast(id) => self.press_toast(id, client),
            Intent::DismissToast(_)
            | Intent::UpdateOpen(_)
            | Intent::UpdateDismiss(_)
            | Intent::UpdateInstall(_)
            | Intent::UpdateCancel(_) => {
                self.apply_update_intent(&intent);
            }
            Intent::ShowTrash => self.show_trash(client),
            Intent::ShowProjects => self.show_projects(),
            Intent::AskPurge(id) => self.ask_purge(id),
            Intent::AskEmptyTrash => self.ask_empty_trash(),
            Intent::ConfirmYes => self.confirm_yes(client),
            Intent::ConfirmNo => self.confirm_no(),
            Intent::BeginRename(id) => {
                self.begin_rename(id);
            }
            Intent::RenameConfirm => self.confirm_rename(client),
            Intent::RenameCancel => self.cancel_rename(),
            Intent::OpenSettings => self.settings_requested = true,
            Intent::FocusCard(id) => self.focus_target = Some(id),
            Intent::FocusSearch => self.search_focus_pending = true,
            Intent::RetryList => self.retry_list(client),
            Intent::SetOrder(order) => self.set_order(order, client),
            Intent::Search(text) => self.set_query(&text),
        }
    }

    /// Las tarjetas, en orden: «Reanudar» primero y luego la lista.
    pub fn cards(&self, now: UtcMillis) -> Vec<Card> {
        let ordered: Vec<&ListedProject> = sorted_projects(&self.projects, self.order)
            .into_iter()
            .filter(|p| matches_query(p.meta.name.as_str(), &self.query))
            .collect();
        let resume = self
            .resume
            .filter(|id| ordered.iter().any(|p| p.meta.id == *id && p.health == Health::Ok));
        let card = |p: &ListedProject, kind: CardKind| Card {
            kind,
            id: p.meta.id,
            name: p.meta.name.as_str().to_string(),
            when: relative_time(now, p.meta.modified_at),
            locked_elsewhere: p.locked_elsewhere,
            damaged: match &p.health {
                Health::Damaged(reason) => Some(reason.clone()),
                _ => None,
            },
            highlighted: self.highlight == Some(p.meta.id),
            renaming: self.renaming(p.meta.id),
            opening: self.flow == Flow::Opening(p.meta.id),
        };
        let mut cards = Vec::with_capacity(ordered.len());
        if let Some(p) = resume.and_then(|id| ordered.iter().find(|p| p.meta.id == id)) {
            cards.push(card(p, CardKind::Resume));
        }
        cards.extend(
            ordered
                .iter()
                .filter(|p| Some(p.meta.id) != resume)
                .map(|p| card(p, CardKind::Project)),
        );
        cards
    }

    /// El usuario pidió algo en el fotograma pintado (lo ejecuta `Update`).
    pub fn request(&mut self, intent: Intent) {
        self.intents.push(intent);
    }

    /// Ejecuta SOLO lo pedido con los botones del aviso de actualización, que no necesita el almacén:
    /// en el editor, donde `projects_actions` no corre, también se puede cancelar una descarga.
    pub fn apply_update_intents(&mut self) {
        for intent in std::mem::take(&mut self.intents) {
            if !self.apply_update_intent(&intent) {
                self.intents.push(intent);
            }
        }
    }

    /// Un botón del aviso de actualización. `false` si la petición es de otra clase.
    fn apply_update_intent(&mut self, intent: &Intent) -> bool {
        let (toast, button) = match intent {
            Intent::UpdateOpen(id) => (*id, UpdateButton::Open),
            Intent::UpdateDismiss(id) => (*id, UpdateButton::Dismiss),
            Intent::UpdateInstall(id) => (*id, UpdateButton::Install),
            Intent::UpdateCancel(id) => (*id, UpdateButton::Cancel),
            Intent::DismissToast(id) => {
                self.toasts.dismiss(*id);
                return true;
            }
            _ => return false,
        };
        self.press_update_toast(toast, button);
        true
    }

    fn take_intents(&mut self) -> Vec<Intent> {
        std::mem::take(&mut self.intents)
    }
}

/// Qué hace una tecla sobre la lista: Supr elimina la tarjeta con el foco (solo en
/// la lista de proyectos: en la papelera borrar para siempre exige confirmación).
pub fn key_intent(
    view: ListView,
    focused: Option<ProjectId>,
    keys: ListKeys,
    renaming: bool,
) -> Option<Intent> {
    // Mientras se escribe un nombre, las teclas son del cuadro de texto.
    if renaming || view != ListView::Projects {
        return None;
    }
    match (focused, keys.delete, keys.f2) {
        (Some(id), true, _) => Some(Intent::Delete(id)),
        (Some(id), false, true) => Some(Intent::BeginRename(id)),
        _ => None,
    }
}

/// Qué hace Escape sobre la pantalla de proyectos. Escape también lo gastan, antes que
/// esto, el renombrado en línea (cancela) y la confirmación de borrado (Cancelar):
/// mientras uno de los dos está activo no hace nada más.
pub fn escape_intent(
    view: ListView,
    renaming: bool,
    confirming: bool,
    search_focused: bool,
    query_empty: bool,
) -> Option<Intent> {
    if renaming || confirming {
        return None;
    }
    match view {
        ListView::Trash => Some(Intent::ShowProjects),
        ListView::Projects => {
            (search_focused && !query_empty).then(|| Intent::Search(String::new()))
        }
    }
}

/// Las teclas de la lista que se pulsaron en este fotograma.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListKeys {
    pub delete: bool,
    pub f2: bool,
}

/// El nombre de proyecto que sugiere un archivo: su nombre sin la extensión,
/// recortado y como mucho 120 caracteres. `None` si no queda nada (entonces el
/// almacén pone «Sin título N»).
fn file_stem(file_name: &str) -> Option<String> {
    let stem = file_name.rsplit_once('.').map_or(file_name, |(stem, _)| stem);
    let trimmed: String = stem.trim().chars().take(120).collect();
    let trimmed = trimmed.trim().to_string();
    (!trimmed.is_empty()).then_some(trimmed)
}

// ---------------------------------------------------------------------------
// Entrar al editor con el proyecto leído
// ---------------------------------------------------------------------------

/// Adopta el proyecto abierto en el editor. Se llama JUSTO después de vaciar
/// los recursos de sesión del proyecto anterior (`apply_screen_transition`): el
/// documento llega a un editor limpio y la sesión del almacén se abre DESPUÉS,
/// sobre lo que se acaba de cargar (así nada ve «sin guardar» lo recién abierto).
///
/// También deja la vista y la cámara como en un arranque: el editor 2D asentado,
/// sin la órbita guardada de la visita anterior.
pub(crate) fn adopt_opened(world: &mut World, opened: PendingOpen) {
    use crate::app::{SavedOrbitRes, ViewTransitionRes};
    use crate::editor_ui::{EditorDocumentRes, EditorHistoryRes, EditorViewRes};
    use crate::file_io::{editor_view_for, FileStatusRes};
    use crate::history::{History, DEFAULT_CAPACITY};
    use crate::project_session::ProjectSessionRes;

    let PendingOpen { id, name, writable, fingerprint, mut document, view, message } = opened;
    // LA MALLA DEL PATRON NO DESAPARECE al entrar: por aqui pasan abrir, reanudar,
    // reabrir y duplicar desde el gestor. Se corrige ANTES del historial y de la
    // base de «lo guardado», asi que no ensucia el proyecto ni se reescribe solo.
    crate::file_io::ensure_usable_grid(&mut document);
    world.resource_mut::<EditorHistoryRes>().0 = History::new(document.clone(), DEFAULT_CAPACITY);
    world.resource_mut::<EditorViewRes>().0 = Some(editor_view_for(view, &document));
    // «Lo guardado» incluye la vista con la que se abre (la del proyecto o el
    // encuadre del papel): si no, un proyecto recién abierto ya constaría como
    // «cambiado» y se reescribiría a los 20 s sin que nadie tocara nada.
    let adopted_view = crate::project_session::view_prefs(world.resource::<EditorViewRes>());
    *world.resource_mut::<ViewTransitionRes>() = ViewTransitionRes::default();
    *world.resource_mut::<SavedOrbitRes>() = SavedOrbitRes::default();
    *world.resource_mut::<ProjectSessionRes>() =
        ProjectSessionRes::begin(id, writable, fingerprint, document.clone(), adopted_view)
            .named(name);
    // Sin pliegues todavía, lo primero es la FORMA: se empieza por la pestaña del árbol.
    if document.is_empty() {
        world
            .resource_mut::<crate::editor_ui::EditorStageRes>()
            .0
            .go(editor_core::stage::DesignStage::Tree);
    }
    world.resource_mut::<EditorDocumentRes>().0 = document;
    world.resource_mut::<FileStatusRes>().0 = message;
}

// ---------------------------------------------------------------------------
// Sistemas
// ---------------------------------------------------------------------------

/// Entra y sale de la visita a la pantalla de proyectos: al entrar pide la lista
/// y el proyecto activo. Corre en cualquier pantalla.
pub fn projects_visit(
    screen: Res<AppScreenRes>,
    mut state: ResMut<ProjectsScreenRes>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    if crate::app_screen::AppScreen::Projects != screen.screen() {
        state.leave_visit();
        return;
    }
    if let Some(mut client) = client {
        state.visit(&mut client);
        state.refresh_list_if_stale(&mut client);
    }
}

/// Aplica las respuestas del almacén a la pantalla de proyectos y, si un
/// proyecto ya está leído, pide entrar en él. Corre en cualquier pantalla.
pub fn projects_replies(
    mut messages: MessageReader<StoreReplyMsg>,
    mut state: ResMut<ProjectsScreenRes>,
    mut pending: ResMut<PendingOpenRes>,
    mut screen: ResMut<AppScreenRes>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    let Some(mut client) = client else { return };
    for message in messages.read() {
        if let Some(opened) = state.on_reply(&message.0, &mut client) {
            // Ya hay uno entregado y sin adoptar: el segundo (no debería existir) no lo
            // pisa. Si traía un bloqueo propio, se suelta; el del mismo proyecto es el
            // del primero y NO se toca.
            if let Some(first) = &pending.0 {
                if opened.writable && opened.id != first.id {
                    client.submit(StoreRequest::Release { id: opened.id });
                }
                continue;
            }
            let id = opened.id;
            pending.0 = Some(opened);
            screen.request(Transition::OpenProject(id));
        }
    }
}

/// Recoge lo que el hilo de importación ya decodificó. Corre en CUALQUIER pantalla (un
/// archivo soltado en el editor también se importa).
pub fn projects_plan_poll(
    mut state: ResMut<ProjectsScreenRes>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    if state.importing() == 0 {
        return;
    }
    let Some(mut client) = client else { return };
    state.poll_planned(&mut client);
}

/// El reloj de la pantalla de proyectos: avisos con «Deshacer», avisos informativos y el
/// tope de espera del «crear / abrir». Corre en CUALQUIER pantalla (un «Deshacer» pedido
/// y luego abandonado en el editor no debe quedarse congelado).
pub fn projects_clock(time: Res<Time>, mut state: ResMut<ProjectsScreenRes>) {
    let dt = time.delta_secs();
    state.tick_toasts(dt);
    state.tick_notices(dt);
    state.tick_flow(dt);
}

/// Ejecuta lo que el usuario pidió: botones (`Intent`) y Ctrl+N.
pub fn projects_actions(
    time: Res<Time>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    alert: Option<Res<crate::import_alert::ImportAlertRes>>,
    settings: Option<Res<crate::settings::SettingsRes>>,
    mut state: ResMut<ProjectsScreenRes>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    let Some(mut client) = client else { return };
    let now = time.elapsed_secs_f64();
    // Con el diálogo de alerta o los ajustes abiertos el teclado es suyo (Escape, Intro):
    // ningún atajo de la lista actúa por detrás.
    let modal = alert.is_some_and(|a| a.is_open()) || settings.is_some_and(|s| s.is_open());
    let keys = keys.filter(|_| !modal);
    if let Some(keys) = keys {
        let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
        if ctrl && keys.just_pressed(KeyCode::KeyN) {
            state.request(Intent::New);
        }
        // Ctrl+F lleva el foco a la búsqueda (solo existe en la lista de proyectos).
        if ctrl && keys.just_pressed(KeyCode::KeyF) && state.view() == ListView::Projects {
            state.request(Intent::FocusSearch);
        }
        if keys.just_pressed(KeyCode::Escape) {
            let searching = state.focused_stop() == Some(crate::keyboard::Stop::Search);
            if let Some(intent) = escape_intent(
                state.view(),
                state.is_renaming(),
                state.confirming().is_some(),
                searching,
                state.query().is_empty(),
            ) {
                state.request(intent);
            }
        }
        if let Some(intent) = key_intent(
            state.view(),
            state.focused_card(),
            ListKeys {
                delete: keys.just_pressed(KeyCode::Delete),
                f2: keys.just_pressed(KeyCode::F2),
            },
            state.is_renaming(),
        ) {
            state.request(intent);
        }
    }
    for intent in state.take_intents() {
        state.apply_intent(intent, now, &mut client);
    }
    // Las miniaturas de lo que se ve (y una pantalla de margen), una vez cada una.
    state.request_thumbs(&mut client);
}

/// Pinta la pantalla de proyectos.
pub fn projects_ui(mut contexts: EguiContexts, mut state: ResMut<ProjectsScreenRes>) -> Result {
    let ctx = contexts.ctx_mut()?;
    paint_projects(ctx, &mut state, now_ms());
    Ok(())
}

/// Pinta sobre el editor los avisos de una actualización en marcha.
pub fn update_toasts_ui(
    mut contexts: EguiContexts,
    mut state: ResMut<ProjectsScreenRes>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    paint_update_toasts(ctx, &mut state);
    Ok(())
}

fn now_ms() -> UtcMillis {
    use project_store::Clock;
    SystemClock.now()
}

mod paint;
pub use paint::{paint_projects, paint_update_toasts, screen_frame};

/// Cablea la pantalla de proyectos en la app.
pub struct ProjectsPlugin;

impl Plugin for ProjectsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ProjectsScreenRes>()
            .init_resource::<PendingOpenRes>()
            .add_systems(Update, projects_visit)
            .add_systems(Update, projects_clock)
            .add_systems(Update, projects_plan_poll.before(projects_replies))
            .add_systems(Update, projects_replies.after(poll_store_replies))
            .add_systems(Update, projects_actions.in_set(ScreenSet::Projects))
            .add_systems(
                bevy_egui::EguiPrimaryContextPass,
                (
                    projects_ui.in_set(ScreenSet::Projects),
                    update_toasts_ui.after(crate::ui::workspace_ui).in_set(ScreenSet::Editor),
                ),
            );
    }
}

#[cfg(test)]
mod tests_papelera;

#[cfg(test)]
mod tests_actualizacion;

#[cfg(test)]
mod tests_rename;

#[cfg(test)]
mod tests_orden;

#[cfg(test)]
mod tests_danado;

#[cfg(test)]
mod tests_carpeta;

#[cfg(test)]
mod tests_teclado;

#[cfg(test)]
mod tests_detalles;

#[cfg(test)]
mod tests_thumbs;

#[cfg(test)]
mod tests_refresco;

#[cfg(test)]
mod tests_durabilidad;

#[cfg(test)]
mod tests_import_hilo;

#[cfg(test)]
mod tests_avisos;

#[cfg(test)]
pub(crate) mod tests_thumbs_support {
    use super::*;
    use project_store::{Health, ProjectMeta, ProjectName};

    pub fn proyecto(id: ProjectId, n: usize) -> ListedProject {
        ListedProject {
            meta: ProjectMeta {
                id,
                name: ProjectName::parse(&format!("P{n:03}")).unwrap(),
                created_at: UtcMillis(0),
                modified_at: UtcMillis(n as i64),
                trashed_at: None,
                format_version: 1,
                revision: 0,
            },
            health: Health::Ok,
            locked_elsewhere: false,
            cache_stale: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_store::block_on::block_on;
    use project_store::{Locks, VPath, Vfs};

    pub(super) fn client() -> StoreClientRes {
        StoreClientRes::inline()
    }

    /// Entrega al estado todo lo que el almacén fue contestando hasta que se
    /// queda quieto; devuelve el proyecto si llegó a abrirse.
    pub(super) fn pump(
        state: &mut ProjectsScreenRes,
        client: &mut StoreClientRes,
    ) -> Option<PendingOpen> {
        let mut opened = None;
        for _ in 0..40 {
            let envelopes = client.drain();
            if envelopes.is_empty() {
                break;
            }
            for e in envelopes {
                if let Some(p) = state.on_reply(&e, client) {
                    opened = Some(p);
                }
            }
        }
        opened
    }

    /// Un proyecto ya creado en el almacén (sin pasar por la pantalla).
    pub(super) fn existing(client: &mut StoreClientRes, name: &str) -> ProjectId {
        client.submit(StoreRequest::Create { name: Some(name.into()) });
        let Ok(StoreReply::Created(meta)) = client.drain().remove(0).result else {
            panic!("Created")
        };
        meta.id
    }

    pub(super) fn listed(state: &mut ProjectsScreenRes, client: &mut StoreClientRes) {
        state.leave_visit();
        state.visit(client);
        pump(state, client);
    }

    /// PM-NEW-1: «Nuevo proyecto» crea «Sin título 1» y lo abre sin diálogo.
    #[test]
    fn nuevo_proyecto_crea_sin_titulo_1_y_lo_entrega_abierto_y_editable() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        assert!(state.new_project(0.0, &mut c));
        let open = pump(&mut state, &mut c).expect("el proyecto nuevo llega abierto");
        assert_eq!(open.name, "Sin título 1");
        assert!(open.writable && open.message.is_none());
        assert!(open.document.is_empty());
        // Queda como proyecto activo para «Reanudar».
        c.submit(StoreRequest::Session);
        let Ok(StoreReply::Session(s)) = c.drain().remove(0).result else { panic!("Session") };
        assert_eq!(s.active, Some(open.id));
    }

    /// El segundo «Nuevo proyecto» mientras el primero está en marcha no crea otro.
    #[test]
    fn un_doble_clic_en_nuevo_crea_un_solo_proyecto() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        assert!(state.new_project(0.0, &mut c));
        assert!(!state.new_project(0.01, &mut c), "ya hay uno en marcha");
        assert!(!state.new_project(5.0, &mut c), "tampoco despues: sigue en marcha");
        pump(&mut state, &mut c);
        listed(&mut state, &mut c);
        assert_eq!(state.cards(UtcMillis(0)).len(), 1, "un solo proyecto");
    }

    /// El antirrebote es de 100 ms aunque el flujo anterior ya haya terminado.
    #[test]
    fn el_antirrebote_de_nuevo_proyecto_es_de_100_ms() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        assert!(state.new_project(10.0, &mut c));
        pump(&mut state, &mut c);
        state.leave_visit();
        state.visit(&mut c); // vuelve a la pantalla: nada en marcha
        pump(&mut state, &mut c);
        assert!(!state.new_project(10.0 + NEW_DEBOUNCE_SECS - 0.001, &mut c), "mismo clic");
        assert!(state.new_project(10.0 + NEW_DEBOUNCE_SECS + 0.001, &mut c), "ya es otro");
    }

    #[test]
    fn abrir_un_proyecto_existente_lo_entrega_con_su_documento() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        assert!(state.open_project(id, &mut c));
        let open = pump(&mut state, &mut c).expect("abre");
        assert_eq!((open.id, open.name.as_str(), open.writable), (id, "Grulla", true));
    }

    /// Un proyecto recién CREADO se abre SIN el título en edición (los atajos M/V/E/Enter
    /// funcionan ya); el nombre se cambia haciendo clic en él.
    #[test]
    fn new_project_not_renaming() {
        use crate::app::{SavedOrbitRes, ViewTransitionRes};
        use crate::editor_ui::{EditorDocumentRes, EditorHistoryRes, EditorViewRes};
        use crate::file_io::FileStatusRes;
        use crate::project_session::ProjectSessionRes;
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        assert!(state.new_project(0.0, &mut c));
        let nuevo = pump(&mut state, &mut c).expect("entra al nuevo");
        let mut world = World::new();
        world.init_resource::<EditorHistoryRes>();
        world.init_resource::<EditorViewRes>();
        world.init_resource::<EditorDocumentRes>();
        world.init_resource::<FileStatusRes>();
        world.init_resource::<ProjectSessionRes>();
        world.init_resource::<SavedOrbitRes>();
        world.init_resource::<crate::editor_ui::EditorStageRes>();
        world.init_resource::<ViewTransitionRes>();
        adopt_opened(&mut world, nuevo);
        let session = world.resource::<ProjectSessionRes>();
        assert!(session.writable(), "el proyecto nuevo es editable");
        assert!(!session.is_renaming(), "el titulo no queda en edicion");
    }

    #[test]
    fn un_doble_clic_en_una_tarjeta_abre_un_solo_proyecto() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        assert!(state.open_project(id, &mut c));
        assert!(!state.open_project(id, &mut c), "el segundo clic se ignora");
        let mut abiertos = 0;
        for e in c.drain() {
            if state.on_reply(&e, &mut c).is_some() {
                abiertos += 1;
            }
        }
        abiertos += usize::from(pump(&mut state, &mut c).is_some());
        assert_eq!(abiertos, 1);
    }

    /// PS-LOCK-1: otra ventana lo tiene => se abre, pero para MIRAR.
    #[test]
    fn si_otra_ventana_lo_tiene_abre_en_solo_lectura_con_mensaje() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Grulla");
        let otra = c.inline_locks().unwrap().peer("otra ventana");
        block_on(otra.acquire(id)).unwrap().unwrap();
        listed(&mut state, &mut c);
        assert!(state.open_project(id, &mut c));
        let open = pump(&mut state, &mut c).expect("abre igualmente");
        assert!(!open.writable);
        assert!(open.message.as_deref().is_some_and(|m| m.contains("solo lectura")), "{open:?}");
        // Y NO se marca como proyecto activo: no es suyo.
        c.submit(StoreRequest::Session);
        let Ok(StoreReply::Session(s)) = c.drain().remove(0).result else { panic!("Session") };
        assert_eq!(s.active, None);
    }

    /// Un proyecto dañado no entra al editor y no se llega a pedir.
    #[test]
    fn un_proyecto_danado_no_se_abre_y_se_explica() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Roto");
        let file = VPath::root().join(&id.as_dir_name()).unwrap().join("project.origami").unwrap();
        block_on(c.inline_store().unwrap().vfs().write_atomic(&file, b"esto no es json"))
            .unwrap()
            .unwrap();
        // Sin `meta.json` el listado tiene que leer el `.origami`, y ahi se ve roto.
        let meta = VPath::root().join(&id.as_dir_name()).unwrap().join("meta.json").unwrap();
        block_on(c.inline_store().unwrap().vfs().remove_file(&meta)).unwrap().unwrap();
        listed(&mut state, &mut c);
        assert!(!state.open_project(id, &mut c));
        assert!(!state.is_busy());
        assert_eq!(state.notices().len(), 1);
        assert_eq!(state.notices()[0].level, Level::Error);
        assert!(state.notices()[0].text.contains("dañado"));
        assert!(c.drain().is_empty(), "no se pidió nada al almacén");
    }

    /// Si leer falla DESPUES de tomar el bloqueo, el bloqueo se suelta.
    #[test]
    fn si_abrir_falla_se_suelta_el_bloqueo_y_se_avisa() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        let file = VPath::root().join(&id.as_dir_name()).unwrap().join("project.origami").unwrap();
        block_on(c.inline_store().unwrap().vfs().remove_file(&file)).unwrap().unwrap();
        assert!(state.open_project(id, &mut c));
        assert!(pump(&mut state, &mut c).is_none());
        assert!(!state.is_busy(), "se puede intentar otra cosa");
        assert_eq!(state.notices().last().unwrap().level, Level::Error);
        // Otra ventana puede tomarlo: no quedó retenido.
        let otra = c.inline_locks().unwrap().peer("otra");
        assert!(block_on(otra.acquire(id)).unwrap().is_ok(), "el bloqueo se soltó");
    }

    /// PM-NAV-1: con un proyecto activo en `session.json`, «Reanudar» va primero.
    #[test]
    fn con_proyecto_activo_la_tarjeta_reanudar_va_la_primera() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let viejo = existing(&mut c, "Viejo");
        c.inline_store().unwrap().vfs().set_now(1_000);
        let reciente = existing(&mut c, "Reciente");
        c.submit(StoreRequest::SetSession { active: Some(viejo) });
        c.drain();
        listed(&mut state, &mut c);
        let tarjetas = state.cards(UtcMillis(2_000));
        let tipos: Vec<_> = tarjetas.iter().map(|t| (t.kind, t.id)).collect();
        assert_eq!(tipos, vec![(CardKind::Resume, viejo), (CardKind::Project, reciente)]);
        assert_eq!(tarjetas.iter().filter(|t| t.id == viejo).count(), 1, "sin duplicar");
    }

    #[test]
    fn sin_proyecto_activo_no_hay_reanudar() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        existing(&mut c, "Uno");
        listed(&mut state, &mut c);
        assert!(state.cards(UtcMillis(0)).iter().all(|t| t.kind == CardKind::Project));
    }

    /// Un proyecto activo que ya no esta en la lista (papelera) no se ofrece.
    #[test]
    fn reanudar_ignora_un_activo_que_ya_no_esta_en_la_lista() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Uno");
        c.submit(StoreRequest::SetSession { active: Some(id) });
        c.submit(StoreRequest::Trash { id });
        c.drain();
        listed(&mut state, &mut c);
        assert!(state.cards(UtcMillis(0)).is_empty());
    }

    #[test]
    fn la_lista_se_pide_una_sola_vez_por_visita() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        state.visit(&mut c);
        state.visit(&mut c);
        assert_eq!(c.drain().len(), 3, "List, Session y Prefs, una vez");
    }

    #[test]
    fn el_relleno_de_la_pantalla_es_opaco_para_tapar_la_escena() {
        let ctx = egui::Context::default();
        assert_eq!(screen_frame(&ctx).fill.a(), 255);
    }

    #[test]
    fn pintar_sin_proyectos_y_con_ellos_no_entra_en_panico() {
        let ctx = egui::Context::default();
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                paint_projects(ctx, &mut state, UtcMillis(0));
            });
        }
        existing(&mut c, "Uno");
        listed(&mut state, &mut c);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            paint_projects(ctx, &mut state, UtcMillis(10_000));
        });
    }

    // ---- T14.3: migración del autoguardado global ----

    fn autoguardado(con_trazo: bool) -> Vec<u8> {
        let mut doc = EditorDocument::default();
        if con_trazo {
            doc.add_crease((0.1, 0.1), (0.9, 0.9), engine::planar::SegmentAssignment::Mountain)
                .unwrap()
                .unwrap();
        }
        formats::project::save_project("autosave", &doc, None).into_bytes()
    }

    fn migrar(state: &mut ProjectsScreenRes, c: &mut StoreClientRes, origen: &str, bytes: Vec<u8>) {
        state.submit_migration(c, origen.to_string(), bytes);
        pump(state, c);
    }

    /// PM-MIG-1: un autoguardado válido y no vacío se recupera UNA vez, con aviso
    /// y un «Abrir» que lleva a él.
    #[test]
    fn un_autoguardado_valido_se_recupera_una_vez_con_aviso_y_abrir() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        migrar(&mut state, &mut c, "C:/viejo/a.origami", autoguardado(true));
        assert_eq!(state.notices().len(), 1);
        let aviso = &state.notices()[0];
        assert_eq!(aviso.level, Level::Info);
        assert!(aviso.text.contains("Se recuperó tu trabajo anterior como «Recuperado»"));
        let id = aviso.open.expect("lleva un Abrir");
        listed(&mut state, &mut c);
        let tarjetas = state.cards(UtcMillis(0));
        assert_eq!(tarjetas.len(), 1);
        assert_eq!((tarjetas[0].id, tarjetas[0].name.as_str()), (id, "Recuperado"));
        assert!(tarjetas[0].highlighted);

        // Repetir (mismo origen y contenido) no crea otro ni avisa.
        migrar(&mut state, &mut c, "C:/viejo/a.origami", autoguardado(true));
        assert_eq!(state.notices().len(), 1, "sin aviso nuevo");
        listed(&mut state, &mut c);
        assert_eq!(state.cards(UtcMillis(0)).len(), 1, "sin proyecto nuevo");
    }

    /// Cambiado el contenido, es otro «Recuperado».
    #[test]
    fn un_contenido_distinto_da_otro_recuperado() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        migrar(&mut state, &mut c, "a", autoguardado(true));
        let mut otro = EditorDocument::default();
        otro.add_crease((0.2, 0.2), (0.5, 0.9), engine::planar::SegmentAssignment::Valley)
            .unwrap()
            .unwrap();
        migrar(
            &mut state,
            &mut c,
            "a",
            formats::project::save_project("autosave", &otro, None).into_bytes(),
        );
        listed(&mut state, &mut c);
        let mut nombres: Vec<_> = state.cards(UtcMillis(0)).into_iter().map(|t| t.name).collect();
        nombres.sort();
        assert_eq!(nombres, ["Recuperado", "Recuperado 2"]);
    }

    #[test]
    fn un_autoguardado_vacio_no_crea_nada_ni_avisa() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        migrar(&mut state, &mut c, "a", autoguardado(false));
        assert!(state.notices().is_empty());
        listed(&mut state, &mut c);
        assert!(state.cards(UtcMillis(0)).is_empty());
    }

    #[test]
    fn un_autoguardado_danado_avisa_y_no_crea_nada() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        migrar(&mut state, &mut c, "a", b"{ esto no es un proyecto".to_vec());
        assert_eq!(state.notices().len(), 1);
        assert_eq!(state.notices()[0].level, Level::Warning);
        assert!(state.notices()[0].text.contains("dañada y se conservó sin tocar"));
        assert_eq!(state.notices()[0].open, None);
        listed(&mut state, &mut c);
        assert!(state.cards(UtcMillis(0)).is_empty());
    }

    /// Tras recuperar, la lista se vuelve a pedir sin re-entrar (para que el
    /// «Recuperado» aparezca aunque la primera lista llegara antes).
    #[test]
    fn recuperar_hace_que_la_lista_se_vuelva_a_pedir() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        state.visit(&mut c);
        pump(&mut state, &mut c);
        assert!(state.is_visiting());
        migrar(&mut state, &mut c, "a", autoguardado(true));
        // Sigue «dentro» de la pantalla (no se re-entra) y la lista queda por pedir.
        assert!(state.is_visiting() && state.list_stale);
        state.refresh_list_if_stale(&mut c);
        assert!(!state.list_stale);
        pump(&mut state, &mut c);
        assert_eq!(state.cards(UtcMillis(0)).len(), 1, "el «Recuperado» aparece");
    }

    // ---- T14.7: importar desde la pantalla de proyectos (PM-IMP-1) ----

    const FOLD_CUADRADO: &str = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0],[0,2]],"edges_assignment":["B","B","B","B","V"]}"#;
    const CP_CUADRADO: &str = "1 -200 -200 200 -200\n1 200 -200 200 200\n1 200 200 -200 200\n1 -200 200 -200 -200\n2 -200 -200 200 200\n";

    fn archivo(nombre: &str, bytes: &[u8]) -> IncomingFile {
        IncomingFile { name: nombre.to_string(), bytes: Ok(bytes.to_vec()) }
    }

    fn con_un_trazo() -> EditorDocument {
        let mut doc = EditorDocument::default();
        doc.add_crease((0.2, 0.2), (0.8, 0.8), engine::planar::SegmentAssignment::Mountain)
            .unwrap()
            .unwrap();
        doc
    }

    fn importar(state: &mut ProjectsScreenRes, c: &mut StoreClientRes, files: Vec<IncomingFile>) {
        state.import_files(files, c);
        assert!(pump(state, c).is_none(), "importar NUNCA abre el proyecto");
    }

    /// Varios archivos no soportados: UN solo lote de alertas, cada una con su nombre y
    /// su causa, y se entrega una sola vez. El archivo bueno sí se importa.
    #[test]
    fn varios_archivos_fallidos_dejan_un_solo_lote_de_alertas() {
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F', 0, 1];
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        importar(
            &mut state,
            &mut c,
            vec![
                archivo("foto.jpg", &jpeg),
                archivo("bueno.fold", FOLD_CUADRADO.as_bytes()),
                archivo("vacio.txt", b"   \n"),
            ],
        );
        let alertas = state.take_import_alerts();
        let nombres: Vec<_> = alertas.iter().filter_map(|a| a.file.clone()).collect();
        assert_eq!(nombres.len(), 2, "{alertas:?}");
        assert!(nombres.contains(&"foto.jpg".to_string()));
        assert!(nombres.contains(&"vacio.txt".to_string()));
        assert!(alertas.iter().all(|a| a.force_cp.is_none()), "en la lista no se fuerza");
        assert!(state.take_import_alerts().is_empty(), "una sola vez");
    }

    /// Un archivo que no se pudo LEER no es una alerta de tipo: va solo al aviso.
    #[test]
    fn un_archivo_que_no_se_pudo_leer_no_abre_alerta() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        importar(
            &mut state,
            &mut c,
            vec![IncomingFile { name: "x.fold".into(), bytes: Err("acceso denegado".into()) }],
        );
        assert!(state.take_import_alerts().is_empty());
    }

    fn nombres(state: &ProjectsScreenRes) -> Vec<String> {
        let mut n: Vec<_> = state.cards(UtcMillis(0)).into_iter().map(|t| t.name).collect();
        n.sort();
        n
    }

    /// Cada formato crea un proyecto NUEVO, con el nombre del archivo, sin abrirlo.
    #[test]
    fn fold_cp_svg_y_origami_crean_cada_uno_un_proyecto_nuevo_con_el_nombre_del_archivo() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let svg = formats::svg::to_svg_with(&con_un_trazo(), formats::style::ExportProfile::Color);
        let origami = formats::project::save_project("", &con_un_trazo(), None);
        importar(
            &mut state,
            &mut c,
            vec![
                archivo("cuadrado.fold", FOLD_CUADRADO.as_bytes()),
                archivo("diagonal.cp", CP_CUADRADO.as_bytes()),
                archivo("dibujo.svg", svg.as_bytes()),
                archivo("grulla.origami", origami.as_bytes()),
            ],
        );
        listed(&mut state, &mut c);
        assert_eq!(nombres(&state), ["cuadrado", "diagonal", "dibujo", "grulla"]);
        // Los de patron guardaron su documento (no son proyectos vacios).
        for tarjeta in state.cards(UtcMillis(0)) {
            c.submit(StoreRequest::Open { id: tarjeta.id });
            let Ok(StoreReply::Opened(abierto)) = c.drain().pop().unwrap().result else {
                panic!("Opened")
            };
            assert!(!abierto.file.document.is_empty(), "{} quedo vacio", tarjeta.name);
        }
        // Un solo aviso de exito por archivo/lote, y el ultimo creado destacado.
        assert!(state.notices().iter().all(|n| n.level != Level::Error), "{:?}", state.notices());
    }

    /// El PDF y el PNG pasan por sus importadores (la firma binaria manda).
    #[test]
    fn un_patron_reconstruido_crea_su_proyecto_con_el_aviso() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let png = crate::reconstruct_ui::cruz_palida_para_tests();
        let image = formats::reconstruct::image_from_file(&png).unwrap();
        let out = formats::reconstruct::reconstruct(image, Default::default()).unwrap();
        let pattern = crate::file_io::reconstructed_pattern(&out).map(|(p, _)| p);
        state.import_pattern("cruz.png".to_string(), pattern, &mut c);
        pump(&mut state, &mut c);
        listed(&mut state, &mut c);
        assert_eq!(nombres(&state), ["cruz"]);
        assert!(
            state.notices().iter().any(|n| n.text.contains("borrador")),
            "{:?}",
            state.notices()
        );
    }

    #[test]
    fn un_pdf_propio_crea_un_proyecto_y_un_png_roto_falla_por_su_importador() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let mut doc = EditorDocument::new(2.0, 8).unwrap();
        doc.add_crease((0.5, 0.0), (0.5, 2.0), engine::planar::SegmentAssignment::Mountain)
            .unwrap()
            .unwrap();
        doc.add_crease((0.0, 1.0), (2.0, 1.0), engine::planar::SegmentAssignment::Valley)
            .unwrap()
            .unwrap();
        let pdf = formats::pdf::to_pdf(
            &doc,
            &formats::pdf::PdfOptions {
                profile: formats::style::ExportProfile::Color,
                legend: false,
                ..Default::default()
            },
        );
        let mut png_roto = vec![0x89u8, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
        png_roto.extend_from_slice(&[0u8; 32]);
        importar(
            &mut state,
            &mut c,
            vec![archivo("hoja.pdf", &pdf), archivo("foto.png", &png_roto)],
        );
        listed(&mut state, &mut c);
        assert_eq!(nombres(&state), ["hoja"], "el PDF creo su proyecto");
        let errores: Vec<_> = state.notices().iter().filter(|n| n.level == Level::Error).collect();
        assert_eq!(errores.len(), 1);
        assert!(errores[0].text.contains("foto.png") && errores[0].text.contains("PNG"));
    }

    /// Un PNG con rejilla propia entra por el importador de imagenes.
    #[test]
    fn un_png_con_rejilla_reconocible_crea_un_proyecto() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let mut doc = EditorDocument::new(2.0, 4).unwrap();
        for i in 1..4 {
            let x = f64::from(i) * 0.5;
            doc.add_crease((x, 0.0), (x, 2.0), engine::planar::SegmentAssignment::Mountain)
                .unwrap()
                .unwrap();
            doc.add_crease((0.0, x), (2.0, x), engine::planar::SegmentAssignment::Valley)
                .unwrap()
                .unwrap();
        }
        let png = formats::raster::to_png(&doc, &formats::raster::RasterOptions::default())
            .expect("exporta");
        importar(&mut state, &mut c, vec![archivo("rejilla.png", &png)]);
        listed(&mut state, &mut c);
        assert_eq!(nombres(&state), ["rejilla"], "{:?}", state.notices());
    }

    /// Un archivo que no es nada falla con causa, y NO crea proyecto.
    #[test]
    fn un_archivo_invalido_avisa_con_la_causa_y_no_crea_nada() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        importar(&mut state, &mut c, vec![archivo("basura.fold", b"esto no es un patron")]);
        listed(&mut state, &mut c);
        assert!(state.cards(UtcMillis(0)).is_empty(), "no se creo nada");
        assert_eq!(state.notices().len(), 1);
        assert_eq!(state.notices()[0].level, Level::Error);
        assert!(state.notices()[0].text.contains("basura.fold"), "{}", state.notices()[0].text);
    }

    #[test]
    fn un_origami_ilegible_no_crea_carpeta_residual() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        importar(&mut state, &mut c, vec![archivo("roto.origami", b"{ no es json")]);
        listed(&mut state, &mut c);
        assert!(state.cards(UtcMillis(0)).is_empty());
        let errores: Vec<_> = state.notices().iter().filter(|n| n.level == Level::Error).collect();
        assert_eq!(errores.len(), 1);
        assert!(errores[0].text.contains("roto.origami"));
    }

    /// Varios archivos: se importan todos los buenos y los fallidos van en UN aviso.
    #[test]
    fn varios_archivos_importan_los_buenos_y_un_unico_aviso_con_los_fallidos() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        importar(
            &mut state,
            &mut c,
            vec![
                archivo("bueno1.fold", FOLD_CUADRADO.as_bytes()),
                archivo("malo1.fold", b"no"),
                archivo("bueno2.cp", CP_CUADRADO.as_bytes()),
                archivo("malo2.origami", b"tampoco"),
            ],
        );
        listed(&mut state, &mut c);
        assert_eq!(nombres(&state), ["bueno1", "bueno2"]);
        let errores: Vec<_> = state.notices().iter().filter(|n| n.level == Level::Error).collect();
        assert_eq!(errores.len(), 1, "UN solo aviso de fallos: {:?}", state.notices());
        assert!(
            errores[0].text.contains("malo1.fold") && errores[0].text.contains("malo2.origami")
        );
        assert!(errores[0].text.contains('2'), "dice cuantos: {}", errores[0].text);
    }

    /// El resumen de cada importación queda disponible UNA vez (lo usa el editor,
    /// donde no se pintan los avisos de la lista).
    #[test]
    fn cada_importacion_deja_un_resumen_que_se_entrega_una_sola_vez() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        assert_eq!(state.take_import_report(), None);
        importar(&mut state, &mut c, vec![archivo("uno.fold", FOLD_CUADRADO.as_bytes())]);
        let resumen = state.take_import_report().expect("resumen");
        assert!(resumen.contains("Se importó «uno.fold»"), "{resumen}");
        assert_eq!(state.take_import_report(), None, "una sola vez");
        importar(
            &mut state,
            &mut c,
            vec![archivo("bueno.cp", CP_CUADRADO.as_bytes()), archivo("malo.fold", b"no")],
        );
        let resumen = state.take_import_report().expect("resumen");
        assert!(
            resumen.contains("Se importó «bueno.cp»") && resumen.contains("malo.fold"),
            "{resumen}"
        );
    }

    /// E.1: una importacion NUEVA reemplaza los avisos de la anterior: ni el
    /// «papel inferido» de A ni su «Abrir» sobreviven cuando se importa B.
    #[test]
    fn una_importacion_nueva_reemplaza_los_avisos_de_la_anterior() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        importar(&mut state, &mut c, vec![archivo("suelto.cp", b"2 0 0 100 100\n3 0 100 100 0\n")]);
        assert!(state.notices().iter().any(|n| n.text.contains("suelto")), "A avisa");
        importar(&mut state, &mut c, vec![archivo("otro.fold", FOLD_CUADRADO.as_bytes())]);
        assert!(
            state.notices().iter().all(|n| !n.text.contains("suelto")),
            "el aviso de A sigue: {:?}",
            state.notices()
        );
        assert!(state.notices().iter().any(|n| n.text.contains("otro")), "B avisa");
    }

    /// E.2: el «Abrir» que queda a la vista es el del proyecto RECIEN importado,
    /// nunca el de uno anterior (los dos avisos convivian y se podia pulsar el viejo).
    #[test]
    fn el_abrir_de_los_avisos_es_solo_el_del_ultimo_proyecto_importado() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        importar(&mut state, &mut c, vec![archivo("uno.fold", FOLD_CUADRADO.as_bytes())]);
        importar(&mut state, &mut c, vec![archivo("dos.fold", FOLD_CUADRADO.as_bytes())]);
        listed(&mut state, &mut c);
        let con_abrir: Vec<_> = state.notices().iter().filter(|n| n.open.is_some()).collect();
        assert_eq!(con_abrir.len(), 1, "{:?}", state.notices());
        assert!(con_abrir[0].text.contains("dos"), "{}", con_abrir[0].text);
        let id_dos = state.cards(UtcMillis(0)).iter().find(|t| t.name == "dos").unwrap().id;
        assert_eq!(con_abrir[0].open, Some(id_dos));
    }

    /// E.1: abrir otro proyecto limpia los avisos de importacion que quedaban.
    #[test]
    fn abrir_un_proyecto_limpia_los_avisos_de_importacion() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        importar(&mut state, &mut c, vec![archivo("suelto.cp", b"2 0 0 100 100\n3 0 100 100 0\n")]);
        listed(&mut state, &mut c);
        let id = state.cards(UtcMillis(0))[0].id;
        assert!(state.open_project(id, &mut c));
        assert!(
            state.notices().iter().all(|n| !n.text.contains("suelto")),
            "{:?}",
            state.notices()
        );
    }

    /// Un archivo que no se pudo leer del disco cuenta como fallido con su causa.
    #[test]
    fn un_archivo_ilegible_del_disco_es_un_fallido_con_causa() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        importar(
            &mut state,
            &mut c,
            vec![IncomingFile { name: "x.fold".into(), bytes: Err("acceso denegado".into()) }],
        );
        let aviso = &state.notices()[0];
        assert_eq!(aviso.level, Level::Error);
        assert!(aviso.text.contains("acceso denegado"), "{}", aviso.text);
    }

    /// Los avisos de la conversion (no soportado, papel inferido...) llegan al usuario.
    #[test]
    fn los_avisos_de_la_conversion_se_conservan() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        // Un .cp sin contorno: el papel se infiere de la caja envolvente (aviso).
        importar(&mut state, &mut c, vec![archivo("suelto.cp", b"2 0 0 100 100\n3 0 100 100 0\n")]);
        let avisos: Vec<_> = state.notices().iter().filter(|n| n.level == Level::Warning).collect();
        assert!(
            avisos.iter().any(|n| n.text.contains("suelto") && n.text.contains("papel")),
            "{:?}",
            state.notices()
        );
    }

    #[test]
    fn un_origami_renombrado_se_reconoce_por_su_contenido() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let origami = formats::project::save_project("Interno", &con_un_trazo(), None);
        importar(&mut state, &mut c, vec![archivo("copia.txt", origami.as_bytes())]);
        listed(&mut state, &mut c);
        assert_eq!(nombres(&state), ["Interno"], "conserva el nombre interno");
    }

    #[test]
    fn el_nombre_sugerido_sale_del_archivo() {
        assert_eq!(file_stem("Mi grulla.origami").as_deref(), Some("Mi grulla"));
        assert_eq!(file_stem("sin_extension").as_deref(), Some("sin_extension"));
        assert_eq!(file_stem("  .fold"), None);
        assert_eq!(file_stem("a.b.c.cp").as_deref(), Some("a.b.c"));
        assert_eq!(file_stem(&format!("{}.cp", "x".repeat(300))).unwrap().chars().count(), 120);
    }

    #[test]
    fn sin_archivos_no_pasa_nada() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        state.import_files(Vec::new(), &mut c);
        assert!(state.notices().is_empty() && c.drain().is_empty());
    }

    #[test]
    fn importar_pide_una_vez_el_selector() {
        let mut state = ProjectsScreenRes::default();
        assert!(!state.take_import_request());
        state.request_import_dialog();
        assert!(state.take_import_request());
        assert!(!state.take_import_request(), "se atiende una sola vez");
    }

    /// Si el guardado del contenido falla DESPUÉS de crear el proyecto, el proyecto
    /// vacío no se queda en la lista: un import fallido no crea nada.
    #[test]
    fn si_falla_el_guardado_del_import_no_queda_un_proyecto_vacio() {
        use project_store::{Fault, Op};
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        state.import_files(vec![archivo("patron.fold", FOLD_CUADRADO.as_bytes())], &mut c);
        // El proyecto ya se creó (el almacén en memoria contesta al instante); antes de
        // que el estado vea `Created` y pida el `Save`, el disco se llena.
        c.inline_store().unwrap().vfs().inject(Op::Write, "project.origami", Fault::Quota, None);
        pump(&mut state, &mut c);
        c.inline_store().unwrap().vfs().clear_faults();
        listed(&mut state, &mut c);
        assert!(
            state.cards(UtcMillis(0)).is_empty(),
            "queda un proyecto vacio: {:?}",
            nombres(&state)
        );
        let errores: Vec<_> = state.notices().iter().filter(|n| n.level == Level::Error).collect();
        assert_eq!(errores.len(), 1);
        assert!(errores[0].text.contains("patron.fold"));
    }
}
