//! Menú Archivo e importación de patrones (Fase 6.5, parte 2).
//!
//! Adaptador de PLATAFORMA sobre el crate puro `formats` (string ↔ tipos):
//! - **Nativo**: diálogos `rfd` bloqueantes (modal estándar de escritorio) y
//!   `std::fs`. Ya NO hay autoguardado global: cada proyecto se guarda en el
//!   almacén (`project_session`), y el archivo antiguo se migra a «Recuperado»
//!   (`legacy_autosave`) sin tocarlo.
//! - **WASM** (el flujo diario): exportar = DESCARGA del navegador
//!   (Blob + anchor); abrir/importar = ventana de PEGADO (decisión
//!   documentada: cero glue async frágil — un `<input file>` asíncrono no
//!   aporta nada que un pegado no dé); el autoguardado va a localStorage.
//! - La RECUPERACIÓN al arrancar (diálogo de «Sesión anterior encontrada») sigue
//!   SOLO en la web cuyo navegador no ofrece OPFS (modo memoria): allí es lo único
//!   que protege el trabajo; con OPFS el autoguardado es el del proyecto.
//!
//! Cargar un proyecto/FOLD RESETEA el historial con el documento cargado
//! (mismo criterio de documento-nuevo que el resto) y aplica las
//! preferencias de vista si vienen sanas.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::app::ViewTransitionRes;
use crate::editor::BuildFeedback;
use crate::editor_ui::{
    enter_editor_at, enter_pattern_editor, EditorDocumentRes, EditorFeedbackRes, EditorHistoryRes,
    EditorRejectionRes, EditorSelectionRes, EditorStageRes, EditorViewRes, RejectionInfo,
};
use crate::editor_view::EditorView;
use crate::history::{History, DEFAULT_CAPACITY};
use crate::import_alert::{ImportAlert, ImportAlertRes, ImportFailure};
use editor_core::document::EditorDocument;
use editor_core::stage::DesignStage;
use formats::style::ExportProfile;

/// Clave/nombre del autoguardado en cada plataforma.
#[cfg(target_arch = "wasm32")]
const AUTOSAVE_KEY: &str = "origami-autosave";
/// Segundos entre comprobaciones de autoguardado (solo escribe si cambió). Solo la web:
/// en escritorio el autoguardado es el del proyecto (`project_session`).
#[cfg(target_arch = "wasm32")]
const AUTOSAVE_PERIOD_SECS: f32 = 20.0;

/// Cuánto se espera antes de revocar la URL de una descarga (S5): ver la prueba.
#[cfg(any(target_arch = "wasm32", test))]
const REVOKE_URL_DELAY_MS: i32 = 1_000;

/// Acción del menú Archivo pendiente de ejecutar (la emite la barra de menú
/// en el pass de egui; la consume [`handle_file_actions`] en Update).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileAction {
    NewProject,
    // Respuestas del diálogo de confirmación de «Proyecto nuevo» (solo las
    // emite `file_windows`; el menú emite únicamente `NewProject`).
    /// Descartar el patrón actual y empezar en blanco.
    NewProjectDiscard,
    /// Exportar el patrón actual a `.origami` y, SOLO si se guardó, empezar.
    NewProjectExportThenStart,
    /// Cerrar el diálogo sin tocar el documento.
    NewProjectCancel,
    OpenProject,
    SaveProject,
    /// Sacar el proyecto abierto a un `.origami` (guarda antes lo pendiente).
    ExportProject,
    // Sustituye al antiguo `ImportFold` (Fase 5, Front E): una ÚNICA entrada
    // para patrones de la comunidad — el formato exacto (FOLD o `.cp` de
    // ORIPA) lo decide `formats::detect` por el CONTENIDO, nunca por la
    // extensión (Decisión 6 del diseño).
    ImportPattern,
    /// Pegar el contenido en vez de abrir un fichero. Era el UNICO camino del
    /// navegador cuando alli no habia selector; ahora que lo hay, se queda como
    /// entrada propia porque sigue siendo util en las dos plataformas: copiar
    /// un FOLD de un foro y pegarlo no exige guardarlo antes en disco.
    ///
    /// Solo sirve para formatos de TEXTO: un PNG o un PDF no se pegan.
    PastePattern,
    ExportFold,
    // Los tres exports del PATRÓN llevan el perfil en la propia acción, no en
    // una preferencia del documento: color o impresión depende de a dónde va el
    // archivo —a la pantalla de otro origamista o a una láser en blanco y
    // negro—, y eso se decide al exportar. Ver `formats::style`.
    ExportSvg(ExportProfile),
    ExportPdf(ExportProfile),
    ExportPng(ExportProfile),
}

#[derive(Resource, Default)]
pub struct FileActionRes(pub Option<FileAction>);

/// Qué tipo de contenido se está cargando (Fase 5, Front E, Decisión 6 del
/// diseño): un proyecto `.origami` completo, o un PATRÓN cuyo formato exacto
/// (FOLD o `.cp` de ORIPA) decide [`formats::detect::detect`] por el CONTENIDO — nunca
/// por la extensión. Sustituye al antiguo `PasteImportRes::as_project: bool`:
/// con dos formatos de patrón posibles detrás de la misma entrada de menú,
/// un `bool` ya no basta para distinguir "qué se está pegando" de "qué
/// formato tiene lo pegado" (esto último ni siquiera se sabe hasta olfatear
/// el contenido).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IncomingKind {
    Project,
    #[default]
    Pattern,
}

/// Ventana de pegado (wasm; en nativo no se usa: rfd abre diálogos reales).
#[derive(Resource, Default)]
pub struct PasteImportRes {
    pub open: bool,
    pub kind: IncomingKind,
    pub text: String,
    pub error: Option<String>,
}

/// Autoguardado pendiente de decisión del usuario (arranque con autosave). Solo la web.
#[cfg(target_arch = "wasm32")]
#[derive(Resource, Default)]
pub struct RecoveryRes(pub Option<String>);

/// Acumulador del temporizador de autoguardado + último estado guardado. Solo la web:
/// en escritorio no tiene contenido (el autoguardado es el del proyecto).
#[derive(Resource, Default)]
pub struct AutosaveRes {
    #[cfg(target_arch = "wasm32")]
    elapsed: f32,
    #[cfg(target_arch = "wasm32")]
    last_saved: Option<EditorDocument>,
}

/// `true` mientras el diálogo «¿Empezar un proyecto nuevo?» está abierto. El
/// documento NO cambia hasta que el usuario responde.
///
/// Solo vive SIN proyecto del almacén (el modo memoria de la web también tiene uno
/// abierto en el editor): con un proyecto abierto, «Proyecto nuevo» guarda el actual y
/// crea otro, sin diálogo
/// (`AfterLeave::NewProject`). Los tests de esta confirmación (los de !31) siguen
/// valiendo para ese camino.
#[derive(Resource, Default)]
pub struct NewProjectConfirmRes(pub bool);

/// ¿«Proyecto nuevo» destruiría trabajo? Mismo criterio de «vacío» que el
/// autoguardado y la recuperación ([`EditorDocument::is_empty`]): un documento
/// vacío no pierde nada, así que se empieza sin preguntar.
pub fn needs_new_project_confirmation(doc: &EditorDocument) -> bool {
    !doc.is_blank()
}

/// Serializa el proyecto actual (documento + vista) como `.origami`.
fn project_json(document: &EditorDocumentRes, view: &EditorViewRes) -> String {
    formats::project::save_project(
        "proyecto",
        &document.0,
        view.0
            .map(|v| formats::project::ViewPrefs { center: v.center, half_extent: v.half_extent }),
    )
}

/// El nombre de esa copia.
const REPORT_COPY: &str = "patron-del-reporte.json";

/// Guarda una copia del patrón para adjuntarla a un reporte. Es un `.origami` con extensión
/// `.json`, porque GitHub no admite adjuntar `.origami`; el editor la abre igual.
pub(crate) fn save_report_copy(
    document: &EditorDocumentRes,
    view: &EditorViewRes,
) -> Result<bool, String> {
    platform::save_text(REPORT_COPY, "json", &project_json(document, view))
}

/// Cambia a un documento en blanco y lo avisa en la barra de estado.
#[allow(clippy::too_many_arguments)]
fn start_blank_project(
    document: &mut EditorDocumentRes,
    history: &mut EditorHistoryRes,
    selection: &mut EditorSelectionRes,
    view: &mut EditorViewRes,
    feedback: &mut EditorFeedbackRes,
    status: &mut FileStatusRes,
    stage: &mut EditorStageRes,
    transition: &mut ViewTransitionRes,
) {
    adopt_document(EditorDocument::default(), None, document, history, selection, view, feedback);
    // Un proyecto nuevo empieza por la forma, igual que los del gestor de proyectos.
    enter_editor_at(DesignStage::Tree, stage, transition);
    status.0 = Some("proyecto nuevo".to_string());
}

/// Mensaje de estado del último I/O (visible en la barra de estado).
#[derive(Resource, Default)]
pub struct FileStatusRes(pub Option<String>);

// ---------------------------------------------------------------------------
// Capa de plataforma
// ---------------------------------------------------------------------------

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    /// Guarda BYTES. Es la primitiva: el PDF y el PNG son binarios, y el texto
    /// no es más que un caso particular suyo.
    pub fn save_bytes(
        suggested: &str,
        ext: &str,
        _mime: &str,
        content: &[u8],
    ) -> Result<bool, String> {
        let Some(path) =
            rfd::FileDialog::new().set_file_name(suggested).add_filter(ext, &[ext]).save_file()
        else {
            return Ok(false); // cancelado por el usuario: no es error
        };
        std::fs::write(&path, content).map_err(|e| e.to_string())?;
        Ok(true)
    }

    pub fn save_text(suggested: &str, ext: &str, content: &str) -> Result<bool, String> {
        save_bytes(suggested, ext, "text/plain", content.as_bytes())
    }

    /// `exts` puede traer varias extensiones bajo el mismo filtro (patrón:
    /// `["fold","cp"]`, Fase 5 Front E) — el olfateo del CONTENIDO decide
    /// después cuál de las dos es, la extensión solo acota el diálogo.
    /// Abre BYTES. Es la primitiva, igual que `save_bytes` lo es al escribir:
    /// un PNG no es texto, y el texto SI es un caso particular de los bytes.
    /// El `sender` solo lo usa el navegador (ver el modulo wasm): aqui el
    /// dialogo es BLOQUEANTE y devuelve los bytes en el acto. Esta en la firma
    /// para que el despacho sea UNO solo y no dos ramas con `cfg`.
    /// Varios archivos a la vez (importar a la pantalla de proyectos). Cada uno trae su
    /// nombre y sus bytes, o la causa de que no se pudiera leer.
    pub fn pick_files() -> Vec<(String, Result<Vec<u8>, String>)> {
        let exts = super::all_picker_exts();
        // Dos filtros: lo que se importa y «Todos los archivos». Sin el segundo, un
        // archivo de un tipo que `detect` no conoce no se puede ni elegir, y así nunca
        // se vería la alerta que explica por qué no se abre.
        let Some(paths) = rfd::FileDialog::new()
            .add_filter("proyectos, patrones y formatos reconocidos", &exts)
            .add_filter(super::ALL_FILES_FILTER, &["*"])
            .pick_files()
        else {
            return Vec::new();
        };
        paths
            .into_iter()
            .map(|path| {
                let name =
                    path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                let bytes = std::fs::read(&path).map_err(|e| e.to_string());
                (name, bytes)
            })
            .collect()
    }

    ///
    /// Devuelve el NOMBRE junto a los bytes: `detect` lo usa como pista (un `.orh`
    /// binario sin firma, un `.cp` que no lo es). `all_files` añade el filtro «Todos
    /// los archivos» aparte del de formatos soportados.
    pub fn open_bytes(
        filter_name: &str,
        exts: &[&str],
        all_files: bool,
        _sender: &std::sync::mpsc::Sender<Result<super::OpenedFile, String>>,
    ) -> Result<Option<super::OpenedFile>, String> {
        let mut dialog = rfd::FileDialog::new().add_filter(filter_name, exts);
        if all_files {
            dialog = dialog.add_filter(super::ALL_FILES_FILTER, &["*"]);
        }
        let Some(path) = dialog.pick_file() else {
            return Ok(None);
        };
        let name = super::file_name_of(&path.to_string_lossy());
        std::fs::read(&path)
            .map(|bytes| Some(super::OpenedFile { name, bytes }))
            .map_err(|e| e.to_string())
    }
}

/// El nombre del segundo filtro de los selectores nativos.
#[cfg(not(target_arch = "wasm32"))]
const ALL_FILES_FILTER: &str = "Todos los archivos";

/// Un archivo elegido en el selector: su nombre (pista para `detect`) y sus bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenedFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// El nombre de un archivo a partir de su ruta (admite `\` de Windows y `/`). El
/// navegador ya da el nombre suelto (`File::name`): solo lo usa el selector nativo.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(crate) fn file_name_of(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

#[cfg(target_arch = "wasm32")]
mod platform {
    use super::AUTOSAVE_KEY;
    use wasm_bindgen::JsCast;

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }

    /// Descarga vía Blob + anchor: el "guardar como" del navegador.
    ///
    /// Toma BYTES y construye el Blob sobre un `Uint8Array`, NUNCA sobre un
    /// literal de texto. La diferencia no es cosmética: un `Blob` creado desde
    /// un `JsValue::from_str` trata el contenido como UTF-16 y lo re-codifica a
    /// UTF-8 al serializar, lo que CORROMPE en silencio cualquier binario — el
    /// PDF perdería el comentario de cabecera y todos los offsets de su xref, y
    /// el PNG dejaría de decodificar. Con texto puro daba igual; con PDF y PNG,
    /// no.
    pub fn save_bytes(
        suggested: &str,
        _ext: &str,
        mime: &str,
        content: &[u8],
    ) -> Result<bool, String> {
        let window = web_sys::window().ok_or("sin window")?;
        let document = window.document().ok_or("sin document")?;
        let array = js_sys::Uint8Array::from(content);
        let parts = js_sys::Array::of1(&array.into());
        let bag = web_sys::BlobPropertyBag::new();
        bag.set_type(mime);
        let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &bag)
            .map_err(|_| "no se pudo crear el Blob")?;
        let url = web_sys::Url::create_object_url_with_blob(&blob)
            .map_err(|_| "no se pudo crear la URL")?;
        let anchor: web_sys::HtmlAnchorElement = document
            .create_element("a")
            .map_err(|_| "no se pudo crear el anchor")?
            .dyn_into()
            .map_err(|_| "el elemento no es un anchor")?;
        anchor.set_href(&url);
        anchor.set_download(suggested);
        anchor.click();
        // Revocar justo tras `click()` hace que Safari aborte la descarga: se espera.
        let revoke_url = url.clone();
        let revoke = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = web_sys::Url::revoke_object_url(&revoke_url);
        });
        let scheduled = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            revoke.unchecked_ref(),
            super::REVOKE_URL_DELAY_MS,
        );
        if scheduled.is_err() {
            // Sin temporizador: mejor revocar ya (el comportamiento de siempre) que filtrar el Blob.
            let _ = web_sys::Url::revoke_object_url(&url);
        }
        Ok(true)
    }

    pub fn save_text(suggested: &str, ext: &str, content: &str) -> Result<bool, String> {
        save_bytes(suggested, ext, "text/plain;charset=utf-8", content.as_bytes())
    }

    /// En wasm no hay diálogo síncrono de apertura: el camino es la ventana
    /// de pegado (el llamador la abre al recibir `None`).
    /// Abre el selector de archivos DEL NAVEGADOR y manda los bytes por el
    /// canal cuando el usuario elige.
    ///
    /// No puede devolver los bytes: el usuario elige en un evento del DOM, que
    /// ocurre despues de que esta funcion haya terminado. De ahi el canal.
    ///
    /// Los cierres se `forget`ean a proposito. Es una fuga consciente y
    /// acotada: si se soltaran al salir de la funcion, el DOM llamaria a un
    /// puntero muerto cuando el usuario elija el fichero. El coste es un
    /// puñado de bytes por importacion, frente a un fallo seguro.
    ///
    /// El navegador no tiene dos filtros: `accept` lleva lo soportado y lo
    /// reconocible juntos (`all_files` no cambia nada aquí), y el nombre del archivo
    /// viaja con los bytes para que `detect` lo use de pista.
    pub fn open_bytes(
        _filter_name: &str,
        exts: &[&str],
        _all_files: bool,
        sender: &std::sync::mpsc::Sender<Result<super::OpenedFile, String>>,
    ) -> Result<Option<super::OpenedFile>, String> {
        use wasm_bindgen::closure::Closure;
        use wasm_bindgen::JsCast;

        let document = web_sys::window()
            .and_then(|w| w.document())
            .ok_or_else(|| "sin documento en el navegador".to_string())?;
        let input = document
            .create_element("input")
            .map_err(|_| "no se pudo crear el selector".to_string())?
            .dyn_into::<web_sys::HtmlInputElement>()
            .map_err(|_| "el selector no es un input".to_string())?;
        input.set_type("file");
        let accept: Vec<String> = exts.iter().map(|e| format!(".{e}")).collect();
        input.set_accept(&accept.join(","));

        let entrada = input.clone();
        let canal = sender.clone();
        let al_elegir = Closure::<dyn FnMut()>::new(move || {
            let Some(fichero) = entrada.files().and_then(|f| f.get(0)) else { return };
            let nombre = fichero.name();
            let Ok(lector) = web_sys::FileReader::new() else {
                let _ = canal.send(Err("el navegador no da FileReader".to_string()));
                return;
            };
            let leido = lector.clone();
            let canal_lectura = canal.clone();
            let al_cargar = Closure::<dyn FnMut()>::new(move || match leido.result() {
                Ok(buffer) => {
                    let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
                    let _ =
                        canal_lectura.send(Ok(super::OpenedFile { name: nombre.clone(), bytes }));
                }
                Err(_) => {
                    let _ = canal_lectura.send(Err("lectura fallida".to_string()));
                }
            });
            lector.set_onload(Some(al_cargar.as_ref().unchecked_ref()));
            al_cargar.forget();
            if lector.read_as_array_buffer(&fichero).is_err() {
                let _ = canal.send(Err("no se pudo leer el fichero".to_string()));
            }
        });
        input.set_onchange(Some(al_elegir.as_ref().unchecked_ref()));
        al_elegir.forget();
        input.click();

        // Los bytes llegaran por el canal, no por aqui.
        Ok(None)
    }

    pub fn autosave_write(json: &str) {
        if let Some(s) = storage() {
            let _ = s.set_item(AUTOSAVE_KEY, json);
        }
    }

    pub fn autosave_read() -> Option<String> {
        storage()?.get_item(AUTOSAVE_KEY).ok().flatten()
    }

    pub fn autosave_clear() {
        if let Some(s) = storage() {
            let _ = s.remove_item(AUTOSAVE_KEY);
        }
    }
}

// ---------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------

/// La vista con la que abre un documento: la guardada en el proyecto o, sin ella,
/// el encuadre del papel.
pub(crate) fn editor_view_for(
    prefs: Option<formats::project::ViewPrefs>,
    loaded: &EditorDocument,
) -> EditorView {
    match prefs {
        Some(v) => EditorView {
            center: v.center,
            half_extent: v.half_extent,
            // La rotación de la vista NO se persiste (no está en `ViewPrefs`):
            // un proyecto abre siempre con el papel RECTO, que es lo predecible.
            // Girar la hoja es una ayuda de trabajo del momento, no una
            // propiedad del documento.
            rotation: 0.0,
        },
        None => EditorView::reset(loaded.paper_extent()),
    }
}

/// Adopta un documento cargado por el camino de documento-nuevo del editor:
/// historial reseteado, selección limpia, vista aplicada (o encuadre).
#[allow(clippy::too_many_arguments)]
pub(crate) fn adopt_document(
    mut loaded: EditorDocument,
    view_prefs: Option<formats::project::ViewPrefs>,
    document: &mut EditorDocumentRes,
    history: &mut EditorHistoryRes,
    selection: &mut EditorSelectionRes,
    view: &mut EditorViewRes,
    feedback: &mut EditorFeedbackRes,
) {
    // Por aqui entran TODOS los documentos cargados de archivo/pegado/autoguardado:
    // la malla no puede llegar apagada, de 1x1 ni convertida en mancha.
    ensure_usable_grid(&mut loaded);
    history.0 = History::new(loaded.clone(), DEFAULT_CAPACITY);
    selection.0.clear();
    selection.0.set_hover(None);
    view.0 = Some(editor_view_for(view_prefs, &loaded));
    feedback.0 = BuildFeedback::Idle;
    document.0 = loaded;
}

/// Ejecuta la acción de Archivo pendiente (Update; el I/O nativo bloquea el
/// frame — es un diálogo modal, la UX estándar de escritorio).
#[allow(clippy::too_many_arguments)]
pub fn handle_file_actions(
    mut action: ResMut<FileActionRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut selection: ResMut<EditorSelectionRes>,
    mut view: ResMut<EditorViewRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut paste: ResMut<PasteImportRes>,
    mut pick: ResMut<FilePickRes>,
    mut status: ResMut<FileStatusRes>,
    mut rejection: ResMut<EditorRejectionRes>,
    mut stage: ResMut<EditorStageRes>,
    mut transition: ResMut<ViewTransitionRes>,
    mut confirm: ResMut<NewProjectConfirmRes>,
    mut project: Option<ResMut<crate::project_session::ProjectSessionRes>>,
    mut alerts: ResMut<ImportAlertRes>,
) {
    let Some(act) = action.0.take() else {
        return;
    };
    let done = |s: &mut FileStatusRes, msg: &str| s.0 = Some(msg.to_string());
    match act {
        // «Proyecto nuevo» NO descarta trabajo en silencio: con pliegues abre la
        // confirmación y el documento queda INTACTO hasta que se responda. Sin
        // ella, el autoguardado escribía el vacío encima en <= 20 s y la
        // recuperación ignora los autosaves vacíos: pérdida irreversible.
        FileAction::NewProject => {
            // Con un proyecto del almacén abierto no hay nada que descartar ni que
            // confirmar: se GUARDA el actual (despedida) y se crea otro. Sustituye a la
            // confirmación de !31, que existía para que el autoguardado no pisara con un
            // vacío un trabajo sin proyecto donde guardarlo.
            if let Some(project) = project.as_mut().filter(|p| p.is_active()) {
                project.begin_leave(crate::project_session::AfterLeave::NewProject);
                return;
            }
            if needs_new_project_confirmation(&document.0) {
                confirm.0 = true;
            } else {
                start_blank_project(
                    &mut document,
                    &mut history,
                    &mut selection,
                    &mut view,
                    &mut feedback,
                    &mut status,
                    &mut stage,
                    &mut transition,
                );
            }
        }
        // Las respuestas solo valen con el diálogo abierto: una acción suelta
        // no puede destruir nada.
        FileAction::NewProjectDiscard if confirm.0 => {
            confirm.0 = false;
            start_blank_project(
                &mut document,
                &mut history,
                &mut selection,
                &mut view,
                &mut feedback,
                &mut status,
                &mut stage,
                &mut transition,
            );
        }
        FileAction::NewProjectExportThenStart if confirm.0 => {
            let json = project_json(&document, &view);
            match platform::save_text("proyecto.origami", "origami", &json) {
                Ok(true) => {
                    confirm.0 = false;
                    start_blank_project(
                        &mut document,
                        &mut history,
                        &mut selection,
                        &mut view,
                        &mut feedback,
                        &mut status,
                        &mut stage,
                        &mut transition,
                    );
                }
                // Cerró el selector sin guardar: NO se descarta, el diálogo sigue.
                Ok(false) => {}
                Err(e) => done(&mut status, &format!("no se pudo guardar: {e}")),
            }
        }
        FileAction::NewProjectCancel => confirm.0 = false,
        FileAction::NewProjectDiscard | FileAction::NewProjectExportThenStart => {}
        FileAction::ExportProject => match project.as_mut().filter(|p| p.is_active()) {
            Some(project) => project.request_export(),
            None => done(&mut status, "no hay ningún proyecto abierto que exportar"),
        },
        FileAction::SaveProject => {
            let json = project_json(&document, &view);
            match platform::save_text("proyecto.origami", "origami", &json) {
                Ok(true) => done(&mut status, "proyecto guardado"),
                Ok(false) => {}
                Err(e) => done(&mut status, &format!("no se pudo guardar: {e}")),
            }
        }
        FileAction::ExportFold => match document.0.to_crease_pattern() {
            Ok(cp) => {
                let fold = formats::fold::to_fold(&cp);
                match platform::save_text("patron.fold", "fold", &fold) {
                    Ok(true) => done(&mut status, "FOLD exportado"),
                    Ok(false) => {}
                    Err(e) => done(&mut status, &format!("no se pudo exportar: {e}")),
                }
            }
            Err(e) => done(&mut status, &format!("el trazado no planariza: {e}")),
        },
        // El nombre sugerido lleva el perfil: exportar el mismo patrón en color
        // y en impresión NO debe pisar un archivo con el otro.
        FileAction::ExportSvg(profile) => {
            let svg = formats::svg::to_svg_with(&document.0, profile);
            let name = format!("patron-{}.svg", profile.label());
            match platform::save_bytes(&name, "svg", "image/svg+xml", svg.as_bytes()) {
                Ok(true) => done(&mut status, "SVG exportado"),
                Ok(false) => {}
                Err(e) => done(&mut status, &format!("no se pudo exportar: {e}")),
            }
        }
        FileAction::ExportPdf(profile) => {
            let pdf = formats::pdf::to_pdf(
                &document.0,
                &formats::pdf::PdfOptions { profile, ..Default::default() },
            );
            let name = format!("patron-{}.pdf", profile.label());
            match platform::save_bytes(&name, "pdf", "application/pdf", &pdf) {
                Ok(true) => done(&mut status, "PDF exportado (imprimir al 100 %)"),
                Ok(false) => {}
                Err(e) => done(&mut status, &format!("no se pudo exportar: {e}")),
            }
        }
        FileAction::ExportPng(profile) => {
            let opts = formats::raster::RasterOptions { profile, ..Default::default() };
            match formats::raster::to_png(&document.0, &opts) {
                Ok(png) => {
                    let name = format!("patron-{}.png", profile.label());
                    match platform::save_bytes(&name, "png", "image/png", &png) {
                        Ok(true) => done(&mut status, "imagen exportada"),
                        Ok(false) => {}
                        Err(e) => done(&mut status, &format!("no se pudo exportar: {e}")),
                    }
                }
                Err(e) => done(&mut status, &format!("no se pudo rasterizar: {e}")),
            }
        }
        FileAction::PastePattern => {
            paste.open = true;
            paste.kind = IncomingKind::Pattern;
            paste.text.clear();
            paste.error = None;
        }
        FileAction::OpenProject | FileAction::ImportPattern => {
            let kind = if act == FileAction::OpenProject {
                IncomingKind::Project
            } else {
                IncomingKind::Pattern
            };
            // Filtro nativo: un proyecto es SIEMPRE `.origami`; un patrón
            // acepta las dos extensiones de la comunidad (Decisión 6) — el
            // olfateo del contenido decide después cuál de las dos es.
            // Un patrón ofrece TAMBIÉN lo que `detect` sabe avisar como no
            // soportado: si el diálogo no deja elegirlo, nunca se ve la alerta.
            let pattern_exts = pattern_picker_exts();
            let (filter_name, exts): (&str, &[&str]) = match kind {
                IncomingKind::Project => ("origami", &["origami"]),
                IncomingKind::Pattern => ("patrón y formatos reconocidos", &pattern_exts),
            };
            // El navegador necesita saber QUE se estaba abriendo: sus bytes
            // llegan sueltos por el canal, en otra vuelta del bucle.
            pick.kind = kind;
            let todos = kind == IncomingKind::Pattern;
            match platform::open_bytes(filter_name, exts, todos, &pick.sender) {
                Ok(Some(file)) => match import_picked(&file, kind) {
                    Ok((doc, prefs, note, faltan)) => {
                        if let Some(offer) = offer_for_partial(&file.name, &file.bytes, &doc) {
                            alerts.show(vec![replacing(offer)]);
                        }
                        // El dialogo de violaciones lista los vertices con su
                        // posicion; un import SIN problema limpia el del
                        // anterior para no dejar avisos de otro patron.
                        rejection.0 = faltan;
                        adopt_document(
                            doc,
                            prefs,
                            &mut document,
                            &mut history,
                            &mut selection,
                            &mut view,
                            &mut feedback,
                        );
                        // Abrir o importar es traer un documento a AJUSTARLO: se va
                        // al editor 2D aunque se estuviera en el visor 3D.
                        enter_pattern_editor(&mut stage, &mut transition);
                        done(&mut status, &loaded_message(note));
                    }
                    Err(e) => route_failure(replacing_failure(e), &mut status, &mut alerts),
                },
                // Cancelado (nativo) o selector ya abierto (navegador, cuyos
                // bytes llegaran por el canal a `poll_picked_file`): en ninguno
                // de los dos casos hay nada que hacer aqui.
                Ok(None) => {}
                Err(e) => done(&mut status, &format!("no se pudo abrir: {e}")),
            }
        }
    }
}

/// Abre el selector de archivos cuando la pantalla de proyectos pidió «Importar…» y
/// le entrega lo elegido. Solo escritorio (en la web lo hace `web_import`).
#[cfg(not(target_arch = "wasm32"))]
pub fn projects_import_dialog(
    mut state: ResMut<crate::projects_ui::ProjectsScreenRes>,
    client: Option<NonSendMut<crate::project_store::StoreClientRes>>,
) {
    if !state.take_import_request() {
        return;
    }
    let Some(mut client) = client else { return };
    let files = platform::pick_files()
        .into_iter()
        .map(|(name, bytes)| crate::projects_ui::IncomingFile { name, bytes })
        .collect();
    state.import_files(files, &mut client);
}

/// El autoguardado antiguo de la web (`localStorage`), tal cual, para migrarlo a un
/// proyecto «Recuperado» (T21.5). Solo lee: jamás lo borra.
#[cfg(target_arch = "wasm32")]
pub fn legacy_web_autosave() -> Option<String> {
    platform::autosave_read()
}

/// «Exportar» desde la pantalla de proyectos (una tarjeta o la papelera): el estado ya
/// leyó el `.origami` y aquí se entrega: «Guardar como…» en escritorio, descarga en el
/// navegador.
pub fn projects_export_dialog(mut state: ResMut<crate::projects_ui::ProjectsScreenRes>) {
    let Some((file_name, bytes)) = state.take_export() else { return };
    match platform::save_bytes(&file_name, "origami", "application/json", &bytes) {
        Ok(true) => {
            state.toasts.push_info(format!("Se exportó «{file_name}»."));
        }
        Ok(false) => {}
        Err(e) => state.push_notice(
            crate::projects_ui::Level::Error,
            format!("No se pudo exportar «{file_name}»: {e}"),
            None,
        ),
    }
}

/// Entrega al usuario el `.origami` que dejó listo «Exportar .origami…»: en escritorio
/// el «Guardar como…» propio de una acción explícita, en la web una descarga.
pub fn export_dialog(
    mut ready: ResMut<crate::project_session::ExportReadyRes>,
    mut status: ResMut<FileStatusRes>,
) {
    let Some(export) = ready.0.take() else { return };
    status.0 =
        match platform::save_bytes(&export.file_name, "origami", "application/json", &export.bytes)
        {
            Ok(true) => Some("proyecto exportado".to_string()),
            Ok(false) => None,
            Err(e) => Some(format!("no se pudo exportar: {e}")),
        };
}

/// El registro de importadores. En producción es el de `formats`; las pruebas pueden
/// sustituirlo para demostrar que un formato nuevo entra por TODOS los caminos sin tocar
/// este archivo.
fn registry() -> formats::registry::Registry {
    #[cfg(test)]
    if let Some(r) = REGISTRY_OVERRIDE.with(std::cell::Cell::get) {
        return r;
    }
    formats::registry::REGISTRY
}

#[cfg(test)]
thread_local! {
    static REGISTRY_OVERRIDE: std::cell::Cell<Option<formats::registry::Registry>> =
        const { std::cell::Cell::new(None) };
}

/// Extensiones que ofrecen los selectores de archivo de un patrón: las que se importan Y
/// las que `detect` sabe reconocer. Salen del registro: un formato nuevo aparece solo.
/// Sin las segundas el usuario no podría elegir un `.opx` o un `.jpg` y nunca vería la
/// alerta de «no soportado».
pub(crate) fn pattern_picker_exts() -> Vec<&'static str> {
    registry().picker_extensions()
}

/// Lo que ofrece un selector que acepta TODO (la lista de proyectos y el navegador): el
/// proyecto, los patrones y lo reconocible.
pub(crate) fn all_picker_exts() -> Vec<&'static str> {
    registry().all_picker_extensions()
}

/// Lleva un fallo a donde el usuario lo ve: una ALERTA abre el diálogo modal (y deja
/// el motivo también en la barra de estado, que sigue ahí al cerrarlo); una
/// malformación va solo a la barra.
fn route_failure(failure: ImportFailure, status: &mut FileStatusRes, alerts: &mut ImportAlertRes) {
    status.0 = Some(failure.to_string());
    if let ImportFailure::Alert(alert) = failure {
        alerts.show(vec![*alert]);
    }
}

/// Mensaje de estado tras cargar un documento (Decisión 5.1 del diseño): una
/// LÍNEA DE ESTADO, no un modal. El aviso es informativo, no bloqueante —
/// bloquear con un diálogo por cada patrón importado sería un obstáculo
/// constante para quien importa varios seguidos de la comunidad, y la barra
/// de estado (`ui.rs::status_bar`) ya es PERMANENTE (no es un toast que
/// desaparece solo): el aviso queda a la vista hasta la próxima acción de
/// archivo, tanto tiempo como el usuario necesite para revisar si el papel
/// inferido es el correcto.
fn loaded_message(note: Option<String>) -> String {
    match note {
        Some(n) => format!("{LOADED_PREFIX} — {n}"),
        None => LOADED_PREFIX.to_string(),
    }
}

/// Prefijo de los mensajes de «documento cargado»: lo único de la barra de
/// estado que caduca (los errores se quedan hasta la siguiente acción).
pub const LOADED_PREFIX: &str = "Documento cargado";

/// Segundos que el «documento cargado» permanece en la barra de estado.
pub const LOADED_STATUS_SECS: f64 = 8.0;

/// Borra el «documento cargado» tras [`LOADED_STATUS_SECS`] s. Recuerda qué
/// mensaje vio y desde cuándo: uno nuevo reinicia la cuenta, y cualquier texto
/// que no empiece por [`LOADED_PREFIX`] (un error, por ejemplo) no se toca.
pub fn expire_loaded_status(
    time: Res<Time>,
    mut status: ResMut<FileStatusRes>,
    mut seen: Local<Option<(String, f64)>>,
) {
    let now = time.elapsed_secs_f64();
    let Some(text) = status.0.as_deref().filter(|t| t.starts_with(LOADED_PREFIX)) else {
        *seen = None;
        return;
    };
    match seen.as_ref() {
        Some((previous, since)) if previous == text => {
            if now - since >= LOADED_STATUS_SECS {
                status.0 = None;
                *seen = None;
            }
        }
        _ => *seen = Some((text.to_string(), now)),
    }
}

/// LA REJILLA NO DESAPARECE por cargar un archivo. Si la rejilla resuelta no
/// pinta NI UNA linea interior (todas las familias en 0 o 1: una division son
/// solo los bordes del papel) se pone una a la ESCALA de lo dibujado, y la
/// division base (la que se hereda al reencender «Usar rejilla») se alinea con ella.
///
/// Respeta `GridSpec::Off`: apagarla a mano en el panel es decision del usuario
/// y se conserva. Lo que un archivo no puede hacer es dejarla pelada por un
/// valor transitorio del import (division 1 heredada cuando el patron no
/// re-planariza y se salta la inferencia).
fn ensure_visible_grid(doc: &mut EditorDocument) {
    use editor_core::document::{GridFamilies, GridSpec};
    if doc.grid_spec() == GridSpec::Off {
        return;
    }
    let f = doc.grid_families();
    let visible = f.vertical > 1 || f.horizontal > 1 || f.diag45 > 0 || doc.polar_grid().is_some();
    if visible {
        // La division base tambien: un `Off -> Inherit` posterior no puede caer en 1x1.
        if doc.grid_divisions() <= 1 {
            let _ = doc.set_grid_divisions(f.vertical.max(f.horizontal).max(f.diag45).max(4));
        }
        return;
    }
    let vertices: Vec<(f64, f64)> = doc
        .elements()
        .iter()
        .flat_map(|e| {
            let (a, b) = e.kind.endpoints();
            [a, b]
        })
        .collect();
    let escala = editor_core::grid_inference::grid_by_scale(doc.paper_extent(), &vertices);
    let _ = doc.set_grid_divisions(escala.vertical.max(escala.horizontal));
    doc.set_grid_families(GridFamilies {
        vertical: if f.vertical > 1 { f.vertical } else { escala.vertical },
        horizontal: if f.horizontal > 1 { f.horizontal } else { escala.horizontal },
        diag45: f.diag45,
    });
}

/// Tope de divisiones por familia con el que la rejilla sigue siendo UTIL al entrar.
///
/// Medido sobre los proyectos guardados y la inferencia: una rejilla exacta de 44x44
/// (papel de 373) deja celdas de ~18 px con el papel encuadrado en ~800 px, y la
/// grulla inferida (51x51) ~15 px; a 64 son ~12 px, el limite en que aun se
/// distingue (el mismo tope de `grid_by_scale`, que ya documenta que por encima
/// «el lienzo se vuelve una mancha»). Por encima se baja a un DIVISOR de la cuenta,
/// que conserva alineadas las lineas con el patron; sin divisor practico (cuenta
/// prima), a la rejilla de escala. El usuario la sube a mano en el panel Rejilla.
pub(crate) const MAX_PRACTICAL_GRID_DIVISIONS: u32 = 64;

/// Menor cuenta que aun pinta lineas interiores utiles.
const MIN_PRACTICAL_GRID_DIVISIONS: u32 = 4;

/// La nota que se le dice al usuario cuando la inferencia no encontro una rejilla regular
/// (texto aprobado, sin jerga: el razonamiento tecnico va al registro).
///
/// - `de_escala`: se puso una rejilla de ayuda a la escala del patron. `families` es la
///   rejilla REAL que vera el editor (tras `ensure_usable_grid`), no un valor fijo.
/// - sin `de_escala`: solo fallaron las diagonales; los ejes si encajaron.
fn grid_note_for_user(families: editor_core::document::GridFamilies, de_escala: bool) -> String {
    const IMAN: &str = "El imán a extremos, cruces y puntos medios funciona igual sin rejilla.";
    if de_escala {
        format!(
            concat!(
                "Este patrón no encaja en una rejilla regular: sus pliegues no caen en ",
                "divisiones iguales del papel (es lo normal con ángulos como 22,5° o con ",
                "diseños de árbol). Hemos puesto una rejilla de ayuda de {}×{} a la escala ",
                "del patrón; no es la suya, y puedes cambiarla en el panel Rejilla. {}"
            ),
            families.vertical, families.horizontal, IMAN
        )
    } else {
        format!(
            concat!(
                "Las diagonales de este patrón no encajan en una rejilla regular (es lo ",
                "normal con ángulos como 22,5°); la rejilla se queda sin diagonales y puedes ",
                "cambiarla en el panel Rejilla. {}"
            ),
            IMAN
        )
    }
}

/// LA MALLA DEL PATRON NO DESAPARECE NUNCA al ENTRAR a un documento cargado (desde el
/// gestor de proyectos, abrir archivo, pegar, recuperar el autoguardado).
///
/// A diferencia de [`ensure_visible_grid`] —que respeta un `Off` puesto en la
/// sesion— aqui TAMBIEN se enciende una rejilla guardada como apagada: lo que se
/// guardo ya no es una decision de quien entra, y el usuario puede apagarla de
/// nuevo con el control del panel durante la sesion. Ademas una rejilla
/// impracticable por DENSA se baja a [`MAX_PRACTICAL_GRID_DIVISIONS`].
pub(crate) fn ensure_usable_grid(doc: &mut EditorDocument) {
    use editor_core::document::{GridFamilies, GridSpec};
    if doc.grid_spec() == GridSpec::Off {
        doc.set_grid_spec(GridSpec::Inherit);
    }
    ensure_visible_grid(doc);

    let f = doc.grid_families();
    let densa = |n: u32| n > MAX_PRACTICAL_GRID_DIVISIONS;
    if !(densa(f.vertical) || densa(f.horizontal) || densa(f.diag45)) {
        return;
    }
    let vertices: Vec<(f64, f64)> = doc
        .elements()
        .iter()
        .flat_map(|e| {
            let (a, b) = e.kind.endpoints();
            [a, b]
        })
        .collect();
    let escala = editor_core::grid_inference::grid_by_scale(doc.paper_extent(), &vertices);
    let practica = |n: u32, de_escala: u32| -> u32 {
        if !densa(n) {
            return n;
        }
        (MIN_PRACTICAL_GRID_DIVISIONS..=MAX_PRACTICAL_GRID_DIVISIONS)
            .rev()
            .find(|d| n.is_multiple_of(*d))
            .unwrap_or(de_escala)
    };
    let nueva = GridFamilies {
        vertical: practica(f.vertical, escala.vertical),
        horizontal: practica(f.horizontal, escala.horizontal),
        diag45: practica(f.diag45, escala.vertical.max(escala.horizontal)),
    };
    let _ = doc.set_grid_divisions(nueva.vertical.max(nueva.horizontal).max(nueva.diag45));
    doc.set_grid_families(nueva);
}

/// Importa un archivo elegido en un selector (con su nombre como pista) y le pone el
/// nombre a la alerta, si la hay.
fn import_picked(file: &OpenedFile, kind: IncomingKind) -> Result<Importado, ImportFailure> {
    import_bytes_con_nombre(&file.bytes, kind, Some(&file.name))
        .map_err(|f| f.with_file(&file.name))
}

/// Lo mismo que el camino de verdad, para las pruebas que solo miran el documento y el
/// aviso, con el error ya en texto.
#[cfg(test)]
fn parse_incoming(
    text: &str,
    kind: IncomingKind,
) -> Result<(EditorDocument, Option<formats::project::ViewPrefs>, Option<String>), String> {
    parse_incoming_bytes(text.as_bytes(), kind)
}

/// Un documento importado, sus preferencias de vista, el aviso de la barra de
/// estado y, si se pidio, los vertices que bloquean el plegado (localizables).
type Importado =
    (EditorDocument, Option<formats::project::ViewPrefs>, Option<String>, Option<RejectionInfo>);

/// De un `CreasePattern` recien parseado al DOCUMENTO editable, con sus avisos (papel
/// por caja envolvente, rejilla inferida): lo comparten TODOS los caminos de patron. Y
/// si `localizar` es cierto, ademas
/// busca en el patron YA PLANARIZADO los vertices interiores con dos pliegues
/// en angulo (0 GDL: bloquean el plegado) y los devuelve como un
/// [`RejectionInfo`] con su POSICION DE PAPEL, listo para el dialogo del
/// editor que enfoca el lienzo. Se mide sobre el documento y no sobre el CP
/// crudo del importador porque el papel se traslada al importar: las
/// coordenadas que ve el usuario son las del documento.
///
/// `roles` es el ROL de cada pliegue de `cp` que da el registro (`PatternImport.roles`, en
/// paralelo a `cp.creases`): se guarda en el `info` de cada trazo (lo que lee «Calcular montes y
/// valles»). `None` = todo con el valor por defecto (`MvReal`).
fn document_from_pattern_localizando(
    cp: &engine::cp::CreasePattern,
    roles: Option<&[engine::assignment::role::CreaseRole]>,
    mut avisos: Vec<String>,
    localizar: bool,
) -> Result<Importado, String> {
    // `PaperFallback::BoundingBox` (Front A): a diferencia de
    // presets/candidatos del VAE (que siguen en modo ESTRICTO, un CP
    // sin Border ahí es un bug del generador), un patrón de la
    // comunidad —sobre todo `.cp`, que casi nunca declara un
    // contorno— es un fichero AJENO: sin lazo Border cerrado, el
    // papel se infiere de la caja envolvente en vez de rechazar el
    // fichero.
    let imported = editor_core::import::document_from_crease_pattern_with(
        cp,
        &editor_core::import::ImportOptions {
            // Transitorio: `set_grid_spec` unas líneas más abajo lo
            // sustituye por la rejilla INFERIDA de la geometría
            // importada (Front B) en cuanto el documento existe —
            // antes de eso no hay `paper_extent()` del que inferir
            // nada (orden fijado en `design.md`, Fase 5). El valor
            // exacto no importa: ninguna rama de `set_grid_spec`
            // vuelve a leer `grid_divisions` (ver su doc-comment).
            grid_divisions: 1,
            paper_fallback: editor_core::import::PaperFallback::BoundingBox,
            roles,
        },
    )
    .map_err(|e| format!("el patrón no importa como documento: {e:?}"))?;
    let mut doc = imported.document;

    // La rejilla inferida (Front B) necesita la extensión del papel
    // Y la geometría YA importada (creases traducidas/simplificadas,
    // no las crudas del `.cp`/FOLD) — de ahí que se lea aquí, tras
    // construir el documento, y no antes.
    // Que la rejilla no se pueda inferir NO puede abortar la importacion. La
    // rejilla es una ayuda de DIBUJO; abrir el patron es la funcion. Un patron
    // ajeno a medio rematar —con un pliegue que muere en el aire— es justo lo
    // que se quiere abrir EN EL EDITOR, que es donde se remata. Cuando esto
    // abortaba, el usuario veia «no carga» y en realidad habia cargado.
    let rebuilt = match doc.to_crease_pattern() {
        Ok(cp) => Some(cp),
        Err(e) => {
            avisos.push(format!(
                "el patrón abre pero AÚN NO PLIEGA ({e}); la rejilla no se ha podido inferir"
            ));
            None
        }
    };
    // En un papel redondo la rejilla suele ser radial: con ella no hace falta la otra.
    let polar = rebuilt.as_ref().and_then(|cp| doc.infer_polar_grid(cp));
    if let Some(rebuilt) = rebuilt.as_ref() {
        let vertices: Vec<(f64, f64)> =
            rebuilt.vertices.iter().map(|v| (v.position.x, v.position.y)).collect();
        let segments: Vec<((f64, f64), (f64, f64))> = rebuilt
            .creases
            .iter()
            .map(|c| {
                let a = rebuilt.vertices[c.v0].position;
                let b = rebuilt.vertices[c.v1].position;
                ((a.x, a.y), (b.x, b.y))
            })
            .collect();
        let (spec, grid_notes) =
            editor_core::grid_inference::infer_grid_spec(doc.paper_extent(), &vertices, &segments);

        // SIN REJILLA EXACTA, REJILLA DE ESCALA — Y SE DECIDE POR FAMILIA, NO
        // POR REJILLA ENTERA. Un patron del metodo del arbol no cae en ninguna y
        // nunca va a caer, asi que la inferencia devuelve `Off` y hace bien:
        // decir «la rejilla es esta» seria mentir. Pero dejar el lienzo sin NI UNA
        // linea de referencia deja al usuario sin nada con lo que medir.
        //
        // Por FAMILIA porque el caso mixto existe y es el que se cuela: un patron
        // puede sacar filas y quedarse sin columnas (`vertical: 0`), y entonces el
        // eje caido se quedaba pelado mientras el otro tenia lineas. Cazado por
        // `un_patron_sin_rejilla_exacta_recibe_una_de_escala`, que con el criterio
        // «solo si cae la rejilla entera» pasaba de largo.
        //
        // Las diagonales se dejan COMO SALIERON: inventarlas sugiere un box
        // pleating que este patron no es.
        let inferidas = match spec {
            editor_core::document::GridSpec::Explicit(f) => f,
            _ => editor_core::document::GridFamilies { vertical: 0, horizontal: 0, diag45: 0 },
        };
        let escala = editor_core::grid_inference::grid_by_scale(doc.paper_extent(), &vertices);
        // UNA division no es una rejilla: son los BORDES del papel. El eje queda
        // sin ni una linea por dentro, que es justo lo que se esta arreglando, asi
        // que cuenta como caido. Y no se pierde nada al sustituirlo: un «1» exacto
        // no describe ninguna estructura interior que valga la pena conservar.
        let sin_lineas = |n: u32| n <= 1;
        let puestas = editor_core::document::GridFamilies {
            vertical: if sin_lineas(inferidas.vertical) {
                escala.vertical
            } else {
                inferidas.vertical
            },
            horizontal: if sin_lineas(inferidas.horizontal) {
                escala.horizontal
            } else {
                inferidas.horizontal
            },
            diag45: inferidas.diag45,
        };
        let de_escala = puestas != inferidas;
        if polar.is_some() {
            doc.set_polar_grid(polar);
        } else {
            doc.set_grid_families(puestas);
        }

        if imported
            .notes
            .iter()
            .any(|n| matches!(n, editor_core::import::ImportNote::PaperInferred { .. }))
        {
            avisos.push(
                "papel inferido de la caja envolvente (puede ser menor que el real: revísalo)"
                    .to_string(),
            );
        }
        for note in &imported.notes {
            if let editor_core::import::ImportNote::SheetsLeftOut { sheets, creases } = note {
                avisos.push(format!(
                    "el archivo trae {} hojas separadas: se ha abierto la mayor y se han dejado \
                     fuera las demás ({creases} líneas)",
                    sheets + 1
                ));
            }
        }

        // Se avisa en cuanto FALTA UNA FAMILIA, no solo cuando cae la
        // rejilla entera: la spec emite `NoGridDetected` POR EJE, y un
        // patrón puede sacar columnas y quedarse sin filas. Quien ve un
        // eje sin snap merece saber por qué tanto como quien no ve
        // rejilla ninguna.
        //
        // Una línea por MOTIVO, no una por eje: tres ejes caídos por la
        // misma razón son un aviso, no tres.
        if !grid_notes.is_empty() && polar.is_none() {
            // El razonamiento tecnico (denominadores, tolerancias, ADR) es para quien
            // depura: va al registro, no a la barra del usuario.
            for editor_core::grid_inference::GridNote::NoGridDetected { axis, reason } in
                &grid_notes
            {
                info!("rejilla sin inferir ({axis:?}): {reason}");
            }
            // Y se dice QUE HACER. Un patron del metodo del arbol (los de Lang) no cae en
            // ninguna rejilla y nunca va a caer: sin esta linea el usuario concluye que
            // el editor no le deja dibujar, cuando el panel de Rejilla se la pone de un
            // clic y el snap de OBJETO no necesita rejilla. El N sale de la rejilla que
            // vera el editor al adoptar el documento (`adopt_opened` aplica
            // `ensure_usable_grid`, que puede recortar un eje denso).
            let aplicada = {
                let mut copia = doc.clone();
                ensure_usable_grid(&mut copia);
                copia.grid_families()
            };
            avisos.push(grid_note_for_user(aplicada, de_escala));
        }
    }

    // La inferencia de arriba no corre si el patron no re-planariza: sin esta red
    // el documento se quedaba con la division transitoria del import (1).
    ensure_visible_grid(&mut doc);

    let mut faltan = None;
    // Sin patron planarizado no hay vertices que medir, y el usuario ya tiene el
    // aviso de «aun no pliega» con el motivo.
    if let (true, Some(rebuilt)) = (localizar, rebuilt.as_ref()) {
        let atascados = formats::raster_import::angled_degree_two(rebuilt);
        if !atascados.is_empty() {
            let (texto, info) = faltan_pliegues(&atascados);
            avisos.push(texto);
            faltan = Some(info);
        }
    }

    // La asignacion montana/valle se juzga en TODOS los caminos (FOLD, .cp, SVG,
    // PDF, PNG), no solo al localizar: un color por TIPO de pliegue la inventa.
    if let Some(rebuilt) = rebuilt.as_ref() {
        avisos.extend(avisos_de_asignacion(rebuilt));
    }

    let note = (!avisos.is_empty()).then(|| avisos.join(" · "));
    Ok((doc, None, note, faltan))
}

/// Cuantos vertices evaluados hacen falta para juzgar la asignacion: con menos,
/// una fraccion no dice nada (un solo vertice mal es el 100 %).
const MIN_VERTICES_MAEKAWA: usize = 8;

/// Fraccion de vertices que incumplen Maekawa por encima de la cual los colores
/// no parecen montana/valle. MEDIDO: un patron con M/V de verdad (hutao.png)
/// incumple 1 de 962 (0,1 %); el dragon de Lang en PDF, cuyos colores marcan
/// TIPOS de pliegue, 219 de 274 (80 %). El 30 % queda lejos de ambos.
const FRACCION_MAEKAWA_SOSPECHOSA: f64 = 0.30;

/// Los avisos sobre la asignacion montana/valle de un patron planarizado:
/// colores que no parecen M/V y vertices de grado impar. Solo avisan; no
/// cambian ninguna asignacion.
fn avisos_de_asignacion(rebuilt: &engine::cp::CreasePattern) -> Vec<String> {
    let d = formats::raster_import::mv_assignment_diagnosis(rebuilt);
    let mut out = Vec::new();
    if d.even_evaluated >= MIN_VERTICES_MAEKAWA
        && d.maekawa_violations as f64 / d.even_evaluated as f64 > FRACCION_MAEKAWA_SOSPECHOSA
    {
        out.push(format!(
            "los colores de este archivo no parecen montaña/valle: {} de {} vértices incumplen \
             Maekawa (en un patrón con montaña/valle de verdad casi ninguno lo hace); seguramente \
             marcan TIPOS de pliegue y la asignación importada es una suposición: antes de \
             plegar pulsa «Calcular montes y valles» (en la barra de herramientas del \
             editor) o revísala a mano",
            d.maekawa_violations, d.even_evaluated
        ));
    }
    if !d.odd_vertices.is_empty() {
        out.push(format!(
            "{} vértice(s) del dibujo tienen un número impar de pliegues: así dibujado no puede \
             plegarse plano, en {}",
            d.odd_vertices.len(),
            lista_de_posiciones(&d.odd_vertices)
        ));
    }
    out
}

/// Cuantas posiciones se escriben en el aviso de la barra de estado; el resto
/// se localiza desde el dialogo.
const POSICIONES_EN_EL_AVISO: usize = 6;

/// Las primeras posiciones como `(x, y)` separadas por comas, con «…» si hay mas.
fn lista_de_posiciones(posiciones: &[(f64, f64)]) -> String {
    let mut lista: Vec<String> = posiciones
        .iter()
        .take(POSICIONES_EN_EL_AVISO)
        .map(|(x, y)| format!("({x:.1}, {y:.1})"))
        .collect();
    if posiciones.len() > POSICIONES_EN_EL_AVISO {
        lista.push("…".to_string());
    }
    lista.join(", ")
}

/// El aviso de los vertices que bloquean el plegado: el texto de la barra de
/// estado y el detalle localizable (un item por vertice, con su posicion).
fn faltan_pliegues(posiciones: &[(f64, f64)]) -> (String, RejectionInfo) {
    let n = posiciones.len();
    let texto = format!(
        "Faltan pliegues: {n} vértice(s) con 2 pliegues en ángulo (bloquean el plegado) en {}",
        lista_de_posiciones(posiciones)
    );
    let items = posiciones
        .iter()
        .map(|&(x, y)| {
            (format!("vértice con 2 pliegues en ángulo en ({x:.1}, {y:.1})"), Some((x, y)))
        })
        .collect();
    // Es un AVISO: el patron se abrio igual. Solo cambia el titulo del dialogo.
    let info = RejectionInfo {
        warning: true,
        summary: format!(
            "Faltan pliegues: {n} vértice(s) interiores con solo 2 pliegues en ángulo. Un vértice \
             así no puede plegarse (0 grados de libertad) y deja el patrón plano en 3D; suele ser \
             un pliegue que no se leyó de la imagen. Click en uno para localizarlo en el lienzo."
        ),
        items,
    };
    (texto, info)
}

/// Qué es un archivo que llega a la pantalla de proyectos.
pub(crate) enum IncomingPlan {
    /// Un `.origami`: el almacén lo valida y lo importa tal cual.
    Project,
    /// Un patrón de otro formato (FOLD, `.cp`, SVG, PDF, PNG), ya convertido a
    /// documento, con los avisos de la conversión.
    Pattern(Box<PatternImport>),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PatternImport {
    pub document: EditorDocument,
    pub view: Option<formats::project::ViewPrefs>,
    pub note: Option<String>,
    /// Si la imagen entró a medias, la oferta de reconstruirla.
    pub offer: Option<Box<ImportAlert>>,
}

/// Decide qué es un archivo entrante y, si es un patrón, lo convierte. Reutiliza el
/// camino de import del editor (`import_bytes_con_nombre`: `detect` por el CONTENIDO,
/// con el nombre solo de pista), así que los avisos de «no soportado» son los de siempre.
///
/// Un `.origami` se reconoce por la extensión y también por el contenido (un
/// proyecto renombrado sigue siendo un proyecto). Lo que falla devuelve la causa y NO
/// crea nada; si es una alerta lleva el nombre del archivo.
pub(crate) fn plan_incoming(name: &str, bytes: &[u8]) -> Result<IncomingPlan, ImportFailure> {
    let is_origami_name =
        name.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("origami"));
    let is_project_content =
        std::str::from_utf8(bytes).is_ok_and(|text| formats::project::load_project(text).is_ok());
    if is_origami_name || is_project_content {
        return Ok(IncomingPlan::Project);
    }
    // El camino que localiza: el aviso de los pliegues que faltan va en la nota, que es
    // lo que la pantalla de proyectos muestra (aqui no hay lienzo que enfocar).
    let (document, view, note, _faltan) =
        import_bytes_con_nombre(bytes, IncomingKind::Pattern, Some(name))
            .map_err(|f| f.with_file(name))?;
    let offer = offer_for_partial(name, bytes, &document).map(Box::new);
    Ok(IncomingPlan::Pattern(Box::new(PatternImport { document, view, note, offer })))
}

/// El camino de las pruebas: sin nombre, sin los vertices localizables y con el error
/// en texto.
#[cfg(test)]
fn parse_incoming_bytes(
    bytes: &[u8],
    kind: IncomingKind,
) -> Result<(EditorDocument, Option<formats::project::ViewPrefs>, Option<String>), String> {
    let (doc, prefs, note, _) =
        import_bytes_con_nombre(bytes, kind, None).map_err(|f| f.to_string())?;
    Ok((doc, prefs, note))
}

/// Una alerta del registro (tipo no soportado, vetado o no reconocido) o una malformación,
/// en el tipo del cliente. Los bytes solo sirven para «Abrir igualmente como .cp» de un
/// texto no reconocido.
fn failure(e: formats::registry::ImportError, bytes: &[u8]) -> ImportFailure {
    use formats::registry::ImportError;
    match e {
        ImportError::Unsupported(u) => {
            ImportFailure::Alert(Box::new(ImportAlert::from_unsupported(&u)))
        }
        ImportError::Unknown(u) => {
            ImportFailure::Alert(Box::new(ImportAlert::from_unknown(&u, bytes)))
        }
        ImportError::Malformed(m) => ImportFailure::Error(m),
    }
}

/// Si lo que no entró es una imagen con algo dibujado, la alerta ofrece reconstruirla. Un fallo que
/// solo iba a la barra de estado pasa a ser alerta, para que la oferta se vea.
fn offer_rebuild(why: ImportFailure, bytes: &[u8]) -> ImportFailure {
    let Some(offer) = crate::reconstruct_ui::Rebuild::probe(bytes) else { return why };
    let mut alert = match why {
        ImportFailure::Alert(alert) => *alert,
        ImportFailure::Error(reason) => ImportAlert {
            file: None,
            kind: "Imagen de un patrón".to_string(),
            reason,
            advice: String::new(),
            recognized: false,
            force_cp: None,
            rebuild: None,
            opened: false,
        },
    };
    alert.advice = "Se puede reconstruir como borrador; habrá que revisarlo.".to_string();
    alert.rebuild = Some(offer);
    ImportFailure::Alert(Box::new(alert))
}

/// Un PNG que abrió pero cuyo patrón no pliega puede estar leído a medias: se ofrece
/// reconstruirlo. Lo que ya se importó no se toca.
fn offer_for_partial(name: &str, bytes: &[u8], document: &EditorDocument) -> Option<ImportAlert> {
    if !bytes.starts_with(b"\x89PNG") {
        return None;
    }
    let pliega = document
        .to_crease_pattern()
        .is_ok_and(|cp| engine::flat_fold::local_flat_foldability_check(&cp, 1e-6).is_ok());
    if pliega {
        return None;
    }
    let offer = crate::reconstruct_ui::Rebuild::probe(bytes)?;
    let alert = ImportAlert {
        file: None,
        kind: "Imagen de un patrón".to_string(),
        reason: "se abrió, pero tal como se leyó no pliega".to_string(),
        advice: "Se puede reconstruir como borrador; habrá que revisarlo.".to_string(),
        recognized: true,
        force_cp: None,
        rebuild: Some(offer),
        opened: true,
    };
    Some(alert.with_file(name))
}

/// La oferta de un import hecho desde el editor: su borrador sustituye al documento, como él.
fn replacing(mut alert: ImportAlert) -> ImportAlert {
    if let Some(rebuild) = &mut alert.rebuild {
        rebuild.replaces = true;
    }
    alert
}

fn replacing_failure(failure: ImportFailure) -> ImportFailure {
    match failure {
        ImportFailure::Alert(a) => ImportFailure::Alert(Box::new(replacing(*a))),
        e => e,
    }
}

/// Lo reconstruido, como documento y con el aviso de que es un borrador.
pub(crate) fn reconstructed_pattern(
    out: &crate::reconstruct_ui::Outcome,
) -> Result<(PatternImport, Option<RejectionInfo>), String> {
    let out = out.as_ref().map_err(|e| format!("No se pudo reconstruir la imagen: {e}"))?;
    let como = match out.cells {
        Some((nx, ny)) => format!("rejilla {nx} × {ny}"),
        None => "sin rejilla".to_string(),
    };
    let mut avisos = vec![format!("borrador reconstruido desde la imagen ({como}): revísalo")];
    if out.computed > 0 {
        avisos.push(if out.folds == Some(true) {
            format!(
                "{} montes/valles los puso el cálculo y pueden no ser los del autor",
                out.computed
            )
        } else {
            format!("en {} pliegues no se distingue si son monte o valle", out.computed)
        });
    }
    avisos.push(match out.folds {
        _ if out.curved => "con pliegues curvos no pliega plano, pero se simula en 3D".to_string(),
        Some(true) => "pliega plano".to_string(),
        Some(false) => "todavía no pliega plano".to_string(),
        None => "no se llegó a comprobar que pliegue".to_string(),
    });
    let (document, view, note, blocking) =
        document_from_pattern_localizando(&out.cp, None, avisos, true)?;
    Ok((PatternImport { document, view, note, offer: None }, blocking))
}

/// El cálculo que terminó, abierto en el editor (mismo camino que un import).
#[allow(clippy::too_many_arguments)]
pub fn open_reconstruction(
    mut rebuilding: ResMut<crate::reconstruct_ui::ReconstructRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut selection: ResMut<EditorSelectionRes>,
    mut view: ResMut<EditorViewRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut status: ResMut<FileStatusRes>,
    mut rejection: ResMut<EditorRejectionRes>,
    mut stage: ResMut<EditorStageRes>,
    mut transition: ResMut<ViewTransitionRes>,
) {
    let Some((_, out)) = rebuilding.take_finished(true) else { return };
    match reconstructed_pattern(&out) {
        Ok((pattern, blocking)) => {
            rejection.0 = blocking;
            adopt_document(
                pattern.document,
                pattern.view,
                &mut document,
                &mut history,
                &mut selection,
                &mut view,
                &mut feedback,
            );
            enter_pattern_editor(&mut stage, &mut transition);
            status.0 = Some(loaded_message(pattern.note));
        }
        Err(e) => status.0 = Some(e),
    }
}

/// El nombre del proyecto del borrador: que no se confunda con lo que ya se importó de la
/// misma imagen. Conserva la extensión, que la lista quita.
fn draft_name(file: Option<&str>) -> String {
    let (stem, ext) = file.unwrap_or("patrón.png").rsplit_once('.').unwrap_or(("patrón", "png"));
    format!("{stem} (reconstruido).{ext}")
}

/// El cálculo de lo que entró por la lista o arrastrando: un proyecto nuevo, en cualquier
/// pantalla; no se toca el documento abierto.
pub fn save_reconstruction(
    mut rebuilding: ResMut<crate::reconstruct_ui::ReconstructRes>,
    mut state: ResMut<crate::projects_ui::ProjectsScreenRes>,
    client: Option<NonSendMut<crate::project_store::StoreClientRes>>,
) {
    let Some(mut client) = client else { return };
    let Some((offer, out)) = rebuilding.take_finished(false) else { return };
    let name = draft_name(offer.name.as_deref());
    let pattern = reconstructed_pattern(&out).map(|(pattern, _)| pattern);
    state.import_pattern(name, pattern, &mut client);
}

/// El import de un archivo: UNA llamada al registro para el diálogo, el selector del
/// navegador, el pegado y (por `plan_incoming`) la lista y el arrastre. `detect` decide por
/// el CONTENIDO —el nombre solo refina—; un tipo no soportado, vetado o no reconocido sale
/// como ALERTA, y una malformación como error. Qué formatos hay, cómo se importa cada uno y
/// cómo dice sus avisos es cosa del registro de `formats`: aquí no hay un `match` por
/// formato.
///
/// El cuarto elemento son los vertices que bloquean el plegado, localizables en el
/// lienzo (hoy solo el import de PNG los da).
fn import_bytes_con_nombre(
    bytes: &[u8],
    kind: IncomingKind,
    name: Option<&str>,
) -> Result<Importado, ImportFailure> {
    use formats::registry::{ImportOutcome, Scope};
    let scope = if kind == IncomingKind::Project { Scope::Project } else { Scope::Pattern };
    let importado = registry().import(bytes, name, scope).map_err(|e| {
        let why = failure(e, bytes);
        if kind == IncomingKind::Pattern {
            offer_rebuild(why, bytes)
        } else {
            why
        }
    })?;
    match importado {
        ImportOutcome::Pattern(p) => Ok(document_from_pattern_localizando(
            &p.cp,
            p.roles.as_deref(),
            p.warnings,
            p.locate_blocking,
        )?),
        ImportOutcome::Project(file) => {
            // Un proyecto cargado pasa por la misma red de rejilla que un patrón (la de
            // `document_from_pattern_localizando`): uno guardado con la división heredada de
            // 1x1 no puede abrir sin líneas. Respeta un `Off` guardado; encenderlo al ENTRAR
            // es cosa de `ensure_usable_grid`.
            let mut document = file.document;
            ensure_visible_grid(&mut document);
            Ok((document, file.view, None, None))
        }
    }
}

/// «Abrir igualmente como .cp»: el usuario sabe que un texto no reconocido ES un `.cp`
/// y lo abre bajo su criterio. El registro avisa de que se revise el resultado, y si no
/// hay NI UN pliegue lo dice (no se abre un documento vacío).
fn import_forced_cp(bytes: &[u8]) -> Result<Importado, ImportFailure> {
    let p = registry().import_as_cp(bytes).map_err(|e| failure(e, bytes))?;
    Ok(document_from_pattern_localizando(&p.cp, p.roles.as_deref(), p.warnings, false)?)
}

/// Puente del selector de archivos del NAVEGADOR hacia la ECS.
///
/// En el navegador el usuario elige el fichero en un evento del DOM y los
/// bytes llegan despues, en otra vuelta del bucle: no hay forma de devolverlos
/// desde la llamada que abre el dialogo. El resultado viaja por canal y un
/// sistema lo recoge, que es el MISMO patron que `InferenceChannelRes` usa para
/// la IA — y por la misma razon: `Resource` exige `Send + Sync` y un
/// `mpsc::Receiver` es `Send` pero no `Sync`, de ahi el `Mutex`.
///
/// En nativo el dialogo es bloqueante y este canal no se usa nunca; existe en
/// los dos objetivos para no llenar el despacho de `cfg`.
#[derive(Resource)]
pub struct FilePickRes {
    sender: std::sync::mpsc::Sender<Result<OpenedFile, String>>,
    receiver: std::sync::Mutex<std::sync::mpsc::Receiver<Result<OpenedFile, String>>>,
    /// Que se estaba abriendo cuando se lanzo el selector: los bytes llegan
    /// sueltos y hay que saber si son un proyecto o un patron.
    kind: IncomingKind,
}

impl FilePickRes {
    /// Solo para tests: entrega un archivo como si el usuario lo hubiera elegido.
    #[cfg(test)]
    pub(crate) fn deliver_for_tests(&self, file: OpenedFile) {
        let _ = self.sender.send(Ok(file));
    }
}

impl Default for FilePickRes {
    fn default() -> Self {
        let (sender, receiver) = std::sync::mpsc::channel();
        Self { sender, receiver: std::sync::Mutex::new(receiver), kind: IncomingKind::Pattern }
    }
}

/// Recoge el fichero que el usuario eligio en el navegador y lo adopta.
///
/// Corre siempre: en nativo el canal esta vacio y el sistema no hace nada.
#[allow(clippy::too_many_arguments)]
pub fn poll_picked_file(
    pick: Res<FilePickRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut selection: ResMut<EditorSelectionRes>,
    mut view: ResMut<EditorViewRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut status: ResMut<FileStatusRes>,
    mut rejection: ResMut<EditorRejectionRes>,
    mut stage: ResMut<EditorStageRes>,
    mut transition: ResMut<ViewTransitionRes>,
    mut alerts: ResMut<ImportAlertRes>,
) {
    let Ok(rx) = pick.receiver.lock() else { return };
    let Ok(mensaje) = rx.try_recv() else { return };
    drop(rx);
    match mensaje {
        // El MISMO import localizador que el dialogo nativo: en la web es por
        // aqui por donde llegan los bytes, y sin esto el aviso de los vertices
        // que bloquean no saldria justo donde mas se usa.
        Ok(file) => match import_picked(&file, pick.kind) {
            Ok((doc, prefs, note, faltan)) => {
                if let Some(offer) = offer_for_partial(&file.name, &file.bytes, &doc) {
                    alerts.show(vec![replacing(offer)]);
                }
                rejection.0 = faltan;
                adopt_document(
                    doc,
                    prefs,
                    &mut document,
                    &mut history,
                    &mut selection,
                    &mut view,
                    &mut feedback,
                );
                enter_pattern_editor(&mut stage, &mut transition);
                status.0 = Some(loaded_message(note));
            }
            Err(e) => route_failure(replacing_failure(e), &mut status, &mut alerts),
        },
        Err(e) => status.0 = Some(format!("no se pudo leer el archivo: {e}")),
    }
}

/// «Abrir igualmente como .cp» desde el diálogo de alerta: abre los bytes con el parser
/// `.cp` y avisa de que se revise el resultado. Cierra también la ventana de pegado
/// (el texto ya se adoptó).
#[allow(clippy::too_many_arguments)]
pub fn apply_forced_cp(
    mut alerts: ResMut<ImportAlertRes>,
    mut paste: ResMut<PasteImportRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut selection: ResMut<EditorSelectionRes>,
    mut view: ResMut<EditorViewRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut status: ResMut<FileStatusRes>,
    mut rejection: ResMut<EditorRejectionRes>,
    mut stage: ResMut<EditorStageRes>,
    mut transition: ResMut<ViewTransitionRes>,
) {
    let Some(bytes) = alerts.take_forced() else { return };
    match import_forced_cp(&bytes) {
        Ok((doc, prefs, note, faltan)) => {
            rejection.0 = faltan;
            adopt_document(
                doc,
                prefs,
                &mut document,
                &mut history,
                &mut selection,
                &mut view,
                &mut feedback,
            );
            enter_pattern_editor(&mut stage, &mut transition);
            status.0 = Some(loaded_message(note));
            paste.open = false;
            paste.text.clear();
            paste.error = None;
        }
        Err(e) => route_failure(e, &mut status, &mut alerts),
    }
}

/// Ventana de pegado (wasm) + diálogo de recuperación del autosave. Corre en
/// el pass de egui, tras los paneles del editor.
#[allow(clippy::too_many_arguments)]
pub fn file_windows(
    mut contexts: EguiContexts,
    mut paste: ResMut<PasteImportRes>,
    #[cfg(target_arch = "wasm32")] mut recovery: ResMut<RecoveryRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut selection: ResMut<EditorSelectionRes>,
    mut view: ResMut<EditorViewRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut status: ResMut<FileStatusRes>,
    mut stage: ResMut<EditorStageRes>,
    mut transition: ResMut<ViewTransitionRes>,
    confirm: Res<NewProjectConfirmRes>,
    mut action: ResMut<FileActionRes>,
    mut alerts: ResMut<ImportAlertRes>,
) -> Result {
    let ctx = contexts.ctx_mut()?;

    // Confirmación de «Proyecto nuevo»: el documento NO cambia hasta que se
    // responde; los botones solo emiten la acción que `handle_file_actions`
    // ejecuta (así la lógica se prueba sin egui).
    if confirm.0 {
        let trazos = document.0.len();
        egui::Window::new("¿Empezar un proyecto nuevo?")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(format!(
                    "Vas a empezar un proyecto nuevo. Se descartará el patrón actual \
                     ({trazos} trazos). ¿Quieres exportarlo antes?"
                ));
                ui.horizontal(|ui| {
                    if ui.button("Exportar .origami y empezar").clicked() {
                        action.0 = Some(FileAction::NewProjectExportThenStart);
                    }
                    if ui.button("Descartar y empezar").clicked() {
                        action.0 = Some(FileAction::NewProjectDiscard);
                    }
                    if ui.button("Cancelar").clicked() {
                        action.0 = Some(FileAction::NewProjectCancel);
                    }
                });
            });
    }

    if paste.open {
        let mut open = true;
        let title = match paste.kind {
            IncomingKind::Project => "Abrir proyecto (pegar JSON)",
            // "Patrón" y no "FOLD": el pegado acepta tanto FOLD como `.cp`
            // de ORIPA, olfateados por el contenido (Fase 5, Decisión 6).
            IncomingKind::Pattern => "Importar patrón (pegar FOLD o .cp)",
        };
        egui::Window::new(title).open(&mut open).default_width(420.0).show(ctx, |ui| {
            ui.label("Pega aquí el contenido del archivo:");
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut paste.text)
                        .desired_rows(8)
                        .desired_width(f32::INFINITY),
                );
            });
            if let Some(e) = &paste.error {
                ui.colored_label(crate::theme::of(ui.ctx()).error, e);
            }
            if ui.button("Cargar").clicked() {
                match import_bytes_con_nombre(paste.text.as_bytes(), paste.kind, None) {
                    Ok((doc, prefs, note, _)) => {
                        adopt_document(
                            doc,
                            prefs,
                            &mut document,
                            &mut history,
                            &mut selection,
                            &mut view,
                            &mut feedback,
                        );
                        enter_pattern_editor(&mut stage, &mut transition);
                        status.0 = Some(loaded_message(note));
                        paste.open = false;
                        paste.text.clear();
                        paste.error = None;
                    }
                    // Un tipo no soportado o no reconocido abre el diálogo modal (con
                    // el texto pegado intacto, por si se corrige); una malformación
                    // se queda en la propia ventana.
                    Err(ImportFailure::Alert(a)) => alerts.show(vec![*a]),
                    Err(ImportFailure::Error(e)) => paste.error = Some(e),
                }
            }
        });
        if !open {
            paste.open = false;
        }
    }

    #[cfg(target_arch = "wasm32")]
    if let Some(json) = recovery.0.clone() {
        egui::Window::new("Sesión anterior encontrada")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label("Hay un autoguardado de la sesión anterior. ¿Recuperarlo?");
                ui.horizontal(|ui| {
                    if ui.button("Recuperar").clicked() {
                        match formats::project::load_project(&json) {
                            Ok(file) => {
                                adopt_document(
                                    file.document,
                                    file.view,
                                    &mut document,
                                    &mut history,
                                    &mut selection,
                                    &mut view,
                                    &mut feedback,
                                );
                                enter_pattern_editor(&mut stage, &mut transition);
                                status.0 = Some("sesión recuperada".to_string());
                            }
                            Err(e) => status.0 = Some(format!("autoguardado ilegible: {e}")),
                        }
                        recovery.0 = None;
                    }
                    if ui.button("Descartar").clicked() {
                        platform::autosave_clear();
                        recovery.0 = None;
                    }
                });
            });
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
/// Arranque del modo SIN almacén (la web cuyo navegador no ofrece OPFS): si hay
/// autoguardado NO VACÍO, se ofrece recuperarlo (nunca se restaura en silencio; un
/// autosave del documento vacío no molesta). Corre UNA vez, cuando se sabe que se
/// trabaja en memoria (`run_if(memory_mode)`).
pub fn check_recovery_in_memory_mode(mut done: Local<bool>, mut recovery: ResMut<RecoveryRes>) {
    if std::mem::replace(&mut *done, true) {
        return;
    }
    if let Some(json) = platform::autosave_read() {
        let is_meaningful =
            formats::project::load_project(&json).map(|f| !f.document.is_blank()).unwrap_or(false);
        if is_meaningful {
            recovery.0 = Some(json);
        }
    }
}

#[cfg(target_arch = "wasm32")]
/// Autoguardado periódico: cada [`AUTOSAVE_PERIOD_SECS`] comprueba si el
/// documento cambió desde lo último guardado y solo entonces escribe.
pub fn autosave_tick(
    time: Res<Time>,
    document: Res<EditorDocumentRes>,
    view: Res<EditorViewRes>,
    mut autosave: ResMut<AutosaveRes>,
) {
    autosave.elapsed += time.delta_secs();
    if autosave.elapsed < AUTOSAVE_PERIOD_SECS {
        return;
    }
    autosave.elapsed = 0.0;
    if autosave.last_saved.as_ref() == Some(&document.0) {
        return;
    }
    let json = formats::project::save_project(
        "autosave",
        &document.0,
        view.0
            .map(|v| formats::project::ViewPrefs { center: v.center, half_extent: v.half_extent }),
    );
    platform::autosave_write(&json);
    autosave.last_saved = Some(document.0.clone());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA: la copia que se adjunta a un reporte se abre como proyecto pese a ser `.json`.
    #[test]
    fn el_borrador_no_se_llama_como_lo_importado() {
        assert_eq!(draft_name(Some("hoja.v2.png")), "hoja.v2 (reconstruido).png");
        assert_eq!(draft_name(None), "patrón (reconstruido).png");
    }

    /// Una imagen que entra A MEDIAS (el patrón no pliega) se abre como siempre y además ofrece
    /// reconstruirla.
    #[test]
    fn una_imagen_leida_a_medias_abre_y_ofrece_reconstruir() {
        let png = crate::reconstruct_ui::patron_colgante_para_tests();
        let Ok(IncomingPlan::Pattern(patron)) = plan_incoming("medias.png", &png) else {
            panic!("abre, como hasta ahora");
        };
        let alerta = patron.offer.expect("con oferta");
        assert!(alerta.opened);
        assert_eq!(alerta.rebuild.and_then(|r| r.name).as_deref(), Some("medias.png"));
        let bien = plan_incoming("bien.fold", FOLD_CUADRADO.as_bytes()).unwrap();
        assert!(matches!(bien, IncomingPlan::Pattern(p) if p.offer.is_none()));
    }

    /// Una imagen que el importador no entiende pero tiene rejilla ofrece reconstruirla; lo
    /// reconstruido abre como documento, y dice que es un borrador.
    #[test]
    fn una_imagen_no_leida_ofrece_reconstruir_y_abre_el_borrador() {
        let png = crate::reconstruct_ui::cruz_palida_para_tests();
        let Err(ImportFailure::Alert(alerta)) = plan_incoming("cruz.png", &png).map(|_| ()) else {
            panic!("debe salir una alerta");
        };
        let oferta = alerta.rebuild.expect("con oferta de reconstruir");
        assert_eq!(oferta.name.as_deref(), Some("cruz.png"));
        let out = formats::reconstruct::reconstruct(
            formats::reconstruct::image_from_file(&oferta.bytes).unwrap(),
            Default::default(),
        );
        let (pattern, _) = reconstructed_pattern(&out).expect("abre como documento");
        assert!(pattern.document.len() >= 3);
        let nota = pattern.note.expect("con aviso");
        assert!(nota.contains("borrador") && nota.contains("2 × 2"), "{nota}");
    }

    #[test]
    fn la_copia_del_reporte_se_vuelve_a_abrir() {
        let json = project_json(&EditorDocumentRes::default(), &EditorViewRes::default());
        let plan = plan_incoming(REPORT_COPY, json.as_bytes()).map_err(|e| e.to_string());
        assert!(matches!(plan, Ok(IncomingPlan::Project)));
    }

    /// S5: Safari puede abortar una descarga si se revoca su URL nada más `click()`;
    /// «Exportar todo» hace una por proyecto. Se espera lo bastante para que el
    /// navegador la haya leído y no tanto como para retener el Blob indefinidamente.
    #[test]
    fn la_url_de_descarga_se_revoca_con_retardo_suficiente_pero_acotado() {
        assert!((1_000..=10_000).contains(&REVOKE_URL_DELAY_MS), "{REVOKE_URL_DELAY_MS} ms");
    }

    // ── Detección por contenido (SDD formatos-de-la-comunidad): TODOS los
    // caminos de import pasan por `formats::detect` y lo no soportado se
    // AVISA con una alerta explícita (tipo, motivo y qué hacer). Sustituyen a
    // los tres `sniff_*` (la clasificación vive y se prueba en `formats::detect`). ──

    const JPEG: [u8; 12] = [0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F', 0, 1];
    const OPX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<java version="1.8.0" class="java.beans.XMLDecoder"><object class="oripa.Doc"/></java>"#;
    const FOLD_PLEGADO: &str = r#"{"frame_classes":["foldedForm"],"vertices_coords":[[0,0],[1,0],[1,1]],"edges_vertices":[[0,1],[1,2],[2,0]],"edges_assignment":["B","B","B"]}"#;
    const SVG_SOLO_IMAGEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="data:image/png;base64,AAAA" width="4" height="4"/></svg>"#;

    fn es_alerta<T: ToString>(err: &T, tipo: &str) {
        let err = err.to_string();
        let err = err.as_str();
        assert!(err.contains("no está soportado"), "dice que no está soportado: {err}");
        assert!(err.contains(tipo), "nombra el tipo detectado ({tipo}): {err}");
    }

    /// Un JPEG por la vía binaria: antes salía «no es texto ni un PNG reconocible».
    #[test]
    fn un_jpeg_se_avisa_como_no_soportado_con_su_tipo() {
        let err = parse_incoming_bytes(&JPEG, IncomingKind::Pattern).expect_err("no importa");
        es_alerta(&err, "JPG");
        assert!(err.contains("FOLD") || err.contains("SVG") || err.contains("PNG"), "{err}");
    }

    /// Pegar (sin archivo ni extensión) también pasa por `detect`.
    #[test]
    fn pegar_un_opx_se_avisa_como_no_soportado() {
        let err = parse_incoming(OPX, IncomingKind::Pattern).expect_err("no importa");
        es_alerta(&err, "ORIPA");
    }

    /// La pantalla de proyectos (`plan_incoming`) lo ve igual: el aviso único
    /// lleva la causa. El nombre refina binarios sin firma (`.orh`).
    #[test]
    fn la_lista_de_proyectos_recibe_la_alerta_con_la_causa() {
        es_alerta(&plan_incoming("a.jpg", &JPEG).err().expect("falla"), "JPG");
        es_alerta(&plan_incoming("a.opx", OPX.as_bytes()).err().expect("falla"), "ORIPA");
        let orh = [0x00u8, 0x13, 0x37, 0x42, 0xFF, 0xFE, 0x80, 0x81];
        es_alerta(&plan_incoming("a.orh", &orh).err().expect("falla"), "Orihime");
    }

    /// Los vetos de CONTENIDO de un formato soportado también son alertas.
    #[test]
    fn los_vetos_de_contenido_son_alertas_tipadas() {
        let e = plan_incoming("m.fold", FOLD_PLEGADO.as_bytes()).err().expect("falla");
        es_alerta(&e, "Modelo plegado");
        let e = parse_incoming(SVG_SOLO_IMAGEN, IncomingKind::Pattern).expect_err("falla");
        es_alerta(&e, "imagen");
        let e = parse_incoming_bytes(b"%PDF-1.4\n%%EOF\n", IncomingKind::Pattern);
        assert!(e.is_err(), "un PDF sin dibujo no importa");
    }

    /// Lo desconocido se explica (no «0 segmentos» ni el parser equivocado).
    #[test]
    fn lo_desconocido_dice_que_no_se_reconoce() {
        let e = parse_incoming("hola mundo, esto no es un patrón", IncomingKind::Pattern)
            .expect_err("falla");
        assert!(e.contains("no reconocido"), "{e}");
        let e =
            parse_incoming_bytes(&[0, 0x13, 0x37, 0x42], IncomingKind::Pattern).expect_err("falla");
        assert!(e.contains("no reconocido"), "{e}");
        let e = parse_incoming_bytes(b"   \n", IncomingKind::Pattern).expect_err("falla");
        assert!(e.contains("vacío"), "{e}");
    }

    /// Un proyecto abierto como PROYECTO sigue su camino sin pasar por `detect`.
    #[test]
    fn un_proyecto_no_pasa_por_la_deteccion_de_patrones() {
        assert!(parse_incoming("{\"no\":\"proyecto\"}", IncomingKind::Project).is_err());
    }

    /// El filtro de los selectores incluye lo que `detect` sabe avisar: sin
    /// esto el usuario nunca podría elegir un `.opx` para ver la alerta.
    #[test]
    fn los_selectores_ofrecen_todo_lo_detectable() {
        let ext = pattern_picker_exts();
        for e in formats::detect::PATTERN_EXTENSIONS
            .iter()
            .chain(formats::detect::DETECTABLE_EXTENSIONS.iter())
        {
            assert!(ext.contains(e), "falta .{e}");
        }
    }

    /// GARANTIZA (tarea 5.4, spec `pattern-import`, escenario "pegar
    /// contenido FOLD en wasm sin fichero"): un patrón pegado en la ventana
    /// de wasm no tiene NI nombre de fichero NI extensión — el `{` inicial
    /// del contenido es la ÚNICA pista, y `parse_incoming` lo despacha como
    /// FOLD igual que si viniera de un fichero `.fold` real.
    #[test]
    fn pegar_fold_en_wasm_sin_fichero_se_reconoce_por_contenido() {
        let fold_text = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0]],"edges_assignment":["B","B","B","B"]}"#;
        let (doc, _prefs, _note) = parse_incoming(fold_text, IncomingKind::Pattern)
            .expect("el `{` inicial basta para despachar como FOLD, sin fichero ni extensión");
        assert_eq!(
            doc.paper_extent(),
            (1.0, 1.0),
            "el cuadrado unidad declarado en el FOLD es el papel importado"
        );
    }

    /// GARANTIZA (tarea 5.5): un texto `.cp` sin ningún `{` se despacha por
    /// la otra rama y produce un documento — el mismo mecanismo de olfateo
    /// que reconoce FOLD por contenido reconoce `.cp` por contenido.
    #[test]
    fn pegar_cp_sin_fichero_se_reconoce_por_contenido() {
        let cp_text =
            "1 0.0 0.0 1.0 0.0\n1 1.0 0.0 1.0 1.0\n1 1.0 1.0 0.0 1.0\n1 0.0 1.0 0.0 0.0\n";
        let (doc, _prefs, _note) = parse_incoming(cp_text, IncomingKind::Pattern)
            .expect(".cp sin fichero ni extensión, reconocido por el primer token entero");
        assert_eq!(
            doc.paper_extent(),
            (1.0, 1.0),
            "el contorno Border del .cp es el papel importado"
        );
    }

    /// GARANTIZA (tarea 5.6, Decisión 3 del diseño): la rejilla del
    /// documento resultante es la INFERIDA de la geometría del patrón
    /// importado (Front B) — no una heredada de ningún documento previo. Un
    /// pliegue en x=1/4 solo encaja en una rejilla de 4 columnas.
    ///
    /// # Por qué las FILAS ya no son 1
    ///
    /// Lo eran, y era incidental al fixture: sus `y` solo tocan los bordes del
    /// papel, así que «1 división» es exacta y a la vez no dibuja NI UNA línea por
    /// dentro. Eso deja un eje pelado —el defecto que el usuario reportó—, y desde
    /// entonces un eje sin líneas interiores se rellena a la ESCALA del patrón. Lo
    /// que este test defiende, que la rejilla sale del PATRÓN y no se hereda, sigue
    /// en pie: las COLUMNAS, que son su corazón, siguen saliendo exactas del
    /// pliegue a x=0,25.
    #[test]
    fn importar_un_patron_usa_la_rejilla_inferida_no_una_heredada() {
        let fold_text = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1],[0.25,0],[0.25,1]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0],[4,5]],"edges_assignment":["B","B","B","B","M"]}"#;
        let (doc, _prefs, _note) = parse_incoming(fold_text, IncomingKind::Pattern)
            .expect("el FOLD con un pliegue a x=0.25 importa");
        assert_eq!(
            doc.grid_spec(),
            editor_core::document::GridSpec::Explicit(editor_core::document::GridFamilies {
                vertical: 4,
                horizontal: 4,
                diag45: 0,
            }),
            "las COLUMNAS se INFIEREN del pliegue a x=0.25 (4, exactas) y no son las de \
             ningún documento previo; las FILAS se rellenan a la ESCALA porque «1» no \
             dibuja ninguna línea interior"
        );
    }

    /// GARANTIZA que un patron SIN rejilla exacta no se queda sin cuadricula.
    ///
    /// Un patron del metodo del arbol —los de Lang— no cae en ninguna rejilla y
    /// nunca va a caer: medido en su `dragon_drop`, la coordenada 0,045459 no
    /// ajusta a ninguna fraccion con denominador <= 512. La inferencia devuelve
    /// `Off` y hace bien. Pero dejar el lienzo sin NI UNA linea de referencia deja
    /// al usuario sin nada con lo que medir, y el patron hay que poder editarlo.
    ///
    /// Se pone una a la ESCALA del patron, y el aviso dice lo que es: ayuda de
    /// dibujo, no la rejilla del patron. La diferencia entre inferir y adivinar
    /// esta en lo que se le CUENTA al usuario.
    #[test]
    fn un_patron_sin_rejilla_exacta_recibe_una_de_escala() {
        // Pliegues en coordenadas irracionales: no hay fraccion que valga.
        let r2 = std::f64::consts::SQRT_2;
        let fold_text = format!(
            r#"{{"vertices_coords":[[0,0],[10,0],[10,10],[0,10],[{a},0],[{a},10],[{b},0],[{b},10]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0],[4,5],[6,7]],"edges_assignment":["B","B","B","B","M","V"]}}"#,
            a = r2,
            b = 3.0 * r2
        );
        let (doc, _prefs, note) =
            parse_incoming(&fold_text, IncomingKind::Pattern).expect("importa");
        let fams = doc.grid_families();
        assert_ne!(
            doc.grid_spec(),
            editor_core::document::GridSpec::Off,
            "no se deja al usuario sin cuadricula"
        );
        assert!(fams.vertical >= 4 && fams.horizontal >= 4, "la cuadricula es usable: {fams:?}");
        assert_eq!(fams.diag45, 0, "las diagonales NO se inventan");
        let n = note.expect("y se avisa");
        let bajo = n.to_lowercase();
        assert!(
            bajo.contains("escala") && bajo.contains("no es la suya"),
            "el aviso dice que es una ayuda de dibujo, no la rejilla del patron: {n}"
        );
    }

    #[test]
    fn un_patron_redondo_se_abre_con_su_rejilla_radial() {
        let star = editor_core::generators::radial_star(14, 2.0).unwrap();
        let fold = formats::fold::to_fold(&star.to_crease_pattern().unwrap());
        let (doc, _, note) = parse_incoming(&fold, IncomingKind::Pattern).expect("importa");
        assert!(doc.round_paper().is_some());
        let polar = doc.polar_grid().expect("rejilla radial");
        assert_eq!(polar.sectors, 14);
        assert_eq!(doc.grid_families(), editor_core::document::GridFamilies::default());
        assert!(note.is_none_or(|n| !n.contains("rejilla")), "no hay nada que avisar");
    }

    /// GARANTIZA que un patron que NO PLIEGA se abre igualmente.
    ///
    /// La inferencia de rejilla necesita re-planarizar el documento, y un
    /// patron ajeno con un pliegue colgante no re-planariza. Eso hacia que una
    /// funcion ACCESORIA —la ayuda de dibujo— abortara la funcion ESENCIAL:
    /// abrir el patron. El usuario veia «no carga» cuando en realidad habia
    /// cargado y se tiraba a la basura.
    ///
    /// Un patron a medio rematar es justo lo que se quiere abrir EN EL EDITOR,
    /// que es donde se remata.
    #[test]
    fn un_patron_que_no_pliega_se_abre_igual() {
        // Cuadrado de papel y un pliegue suelto en el centro que no toca nada:
        // sus dos extremos cuelgan.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <polygon points="0,0 4,0 4,4 0,4" stroke="#000000"/>
            <line x1="1" y1="1" x2="3" y2="2" stroke="#ff0000"/>
        </svg>"##;
        let (doc, _prefs, note) = parse_incoming_bytes(svg.as_bytes(), IncomingKind::Pattern)
            .expect("un patron con un pliegue colgante SE ABRE");
        assert_eq!(doc.paper_extent(), (4.0, 4.0), "el papel es el cuadrado");
        let n = note.expect("y se avisa de que aun no pliega");
        let bajo = n.to_lowercase();
        assert!(
            bajo.contains("pliega") || bajo.contains("planariza"),
            "el aviso dice por que no plegara todavia: {n}"
        );
    }

    /// Lineas INTERIORES que pinta la rejilla del lienzo para este documento
    /// (las mismas cuentas que `draw_editor`).
    fn lineas_de_rejilla(doc: &EditorDocument) -> usize {
        let steps = doc.grid_steps();
        let mut n = crate::editor::grid_lines_layout_extent(
            doc.paper_extent(),
            steps.vertical,
            steps.horizontal,
        )
        .len();
        if let Some(sd) = steps.diag45 {
            n += crate::editor::grid_diagonals_layout_extent(doc.paper_extent(), sd).len();
        }
        n
    }

    /// GARANTIZA que la rejilla NO DESAPARECE nunca al importar: tampoco cuando el
    /// patron no re-planariza. Ese camino se salta la inferencia y dejaba el
    /// documento con la division transitoria del import (1) HEREDADA: una
    /// cuadricula de 1x1, que son solo los bordes del papel, es decir, NINGUNA.
    #[test]
    fn un_patron_que_no_pliega_conserva_la_rejilla() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <polygon points="0,0 4,0 4,4 0,4" stroke="#000000"/>
            <line x1="1" y1="1" x2="3" y2="2" stroke="#ff0000"/>
        </svg>"##;
        let (doc, _prefs, _note) = parse_incoming_bytes(svg.as_bytes(), IncomingKind::Pattern)
            .expect("un patron con un pliegue colgante SE ABRE");
        assert!(lineas_de_rejilla(&doc) > 0, "la rejilla se pinta: {:?}", doc.grid_steps());
        // Y si el usuario la apaga y la vuelve a encender, vuelve con lineas.
        let mut doc = doc;
        doc.set_grid_spec(editor_core::document::GridSpec::Off);
        doc.set_grid_spec(editor_core::document::GridSpec::Inherit);
        assert!(lineas_de_rejilla(&doc) > 0, "reencenderla no la deja en 1x1");
    }

    /// GARANTIZA que abrir un PROYECTO guardado con una rejilla heredada de 1x1
    /// (el que salio del bug de arriba) la recupera con una a la escala del papel.
    #[test]
    fn abrir_un_proyecto_con_rejilla_de_1x1_la_recupera() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <polygon points="0,0 4,0 4,4 0,4" stroke="#000000"/>
            <line x1="1" y1="1" x2="3" y2="2" stroke="#ff0000"/>
        </svg>"##;
        let (mut doc, _p, _n) =
            parse_incoming_bytes(svg.as_bytes(), IncomingKind::Pattern).expect("abre");
        // Reproduce el proyecto defectuoso guardado por versiones anteriores.
        doc.set_grid_spec(editor_core::document::GridSpec::Inherit);
        doc.set_grid_divisions(1).unwrap();
        let json = formats::project::save_project("p", &doc, None);
        let (abierto, _v, _n) = parse_incoming(&json, IncomingKind::Project).expect("abre");
        assert!(lineas_de_rejilla(&abierto) > 0, "{:?}", abierto.grid_steps());
    }

    /// Documento de prueba: papel cuadrado con unos pliegues y la rejilla pedida.
    fn doc_con_pliegues(papel: f64, divisiones: u32) -> EditorDocument {
        use engine::planar::SegmentAssignment::Mountain;
        let mut doc = EditorDocument::new(papel, divisiones).unwrap();
        for i in 1..4 {
            let x = papel * f64::from(i) / 8.0;
            doc.add_crease((x, 0.0), (x, papel), Mountain).unwrap();
        }
        doc
    }

    /// Clase (a) del diagnostico: proyecto guardado con la rejilla heredada de 1x1
    /// (`grid_divisions: 1` y familias a cero), el estado de los proyectos importados
    /// con el defecto antiguo. Al entrar al editor hay que verla.
    #[test]
    fn entrar_con_la_rejilla_de_1x1_heredada_la_deja_visible() {
        let mut doc = doc_con_pliegues(1.0, 1);
        assert_eq!(lineas_de_rejilla(&doc), 0, "el punto de partida es una rejilla invisible");
        ensure_usable_grid(&mut doc);
        assert!(lineas_de_rejilla(&doc) > 0, "{:?}", doc.grid_steps());
    }

    /// La regla del usuario: la malla del patron NO desaparece nunca al entrar. Una
    /// rejilla guardada como APAGADA tambien se enciende (apagarla es cosa de la sesion).
    #[test]
    fn entrar_con_la_rejilla_guardada_apagada_la_enciende() {
        let mut doc = doc_con_pliegues(1.0, 16);
        doc.set_grid_spec(editor_core::document::GridSpec::Off);
        assert_eq!(lineas_de_rejilla(&doc), 0);
        ensure_usable_grid(&mut doc);
        assert!(lineas_de_rejilla(&doc) > 0, "{:?}", doc.grid_spec());
        assert_ne!(doc.grid_spec(), editor_core::document::GridSpec::Off);
    }

    /// Clase (b): una rejilla tan densa que pinta una mancha (o que no se distingue) se
    /// sustituye por un divisor SUYO <= 64, que conserva sus lineas alineadas.
    #[test]
    fn una_rejilla_demasiado_densa_se_reduce_a_un_divisor_practico() {
        use editor_core::document::{GridFamilies, GridSpec};
        let mut doc = doc_con_pliegues(1.0, 16);
        doc.set_grid_spec(GridSpec::Explicit(GridFamilies {
            vertical: 128,
            horizontal: 96,
            diag45: 0,
        }));
        ensure_usable_grid(&mut doc);
        let f = doc.grid_families();
        assert_eq!((f.vertical, f.horizontal), (64, 48), "divisores <= 64 de 128 y 96");
        // Una rejilla de densidad razonable NO se toca.
        let mut doc = doc_con_pliegues(1.0, 16);
        doc.set_grid_spec(GridSpec::Explicit(GridFamilies {
            vertical: 44,
            horizontal: 44,
            diag45: 0,
        }));
        let antes = doc.clone();
        ensure_usable_grid(&mut doc);
        assert_eq!(doc, antes, "44x44 es practica: no se modifica");
    }

    /// Una cuenta densa sin divisor practico (prima) no se deja: cae a la de escala.
    #[test]
    fn una_rejilla_densa_prima_cae_a_la_de_escala() {
        use editor_core::document::{GridFamilies, GridSpec};
        let mut doc = doc_con_pliegues(1.0, 16);
        doc.set_grid_spec(GridSpec::Explicit(GridFamilies {
            vertical: 67,
            horizontal: 67,
            diag45: 0,
        }));
        ensure_usable_grid(&mut doc);
        let f = doc.grid_families();
        assert!((4..=64).contains(&f.vertical) && (4..=64).contains(&f.horizontal), "{f:?}");
    }

    /// Todos los caminos que ADOPTAN un documento cargado (abrir archivo, pegar,
    /// recuperar autoguardado) pasan por `adopt_document`: tambien alli.
    #[test]
    fn adoptar_un_documento_con_la_rejilla_apagada_la_deja_visible() {
        let mut doc = doc_con_pliegues(1.0, 16);
        doc.set_grid_spec(editor_core::document::GridSpec::Off);
        let mut document = EditorDocumentRes::default();
        let mut history =
            EditorHistoryRes(History::new(EditorDocument::default(), DEFAULT_CAPACITY));
        let mut selection = EditorSelectionRes::default();
        let mut view = EditorViewRes::default();
        let mut feedback = EditorFeedbackRes::default();
        adopt_document(
            doc,
            None,
            &mut document,
            &mut history,
            &mut selection,
            &mut view,
            &mut feedback,
        );
        assert!(lineas_de_rejilla(&document.0) > 0);
        assert_eq!(history.0.current(), &document.0, "la historia parte del documento visible");
    }

    /// El FOLD de la grulla del repositorio, por el camino de la app: rejilla visible.
    #[test]
    fn la_grulla_importada_tiene_rejilla_visible() {
        let text = include_str!("../../figure-protocol/tests/fixtures/crane.fold");
        let (doc, _p, _n) = parse_incoming(text, IncomingKind::Pattern).expect("importa");
        eprintln!("grulla: spec {:?} steps {:?}", doc.grid_spec(), doc.grid_steps());
        assert!(lineas_de_rejilla(&doc) > 0);
    }

    /// PDF minimo con un content stream (los tests de aviso del import PDF).
    fn pdf_de(contenido: &str) -> Vec<u8> {
        format!("%PDF-1.3\n<< /Length {} >>\nstream\n{}\nendstream\n", contenido.len(), contenido)
            .into_bytes()
    }

    /// GARANTIZA que las reparaciones de vertices cercanos del PDF se CUENTAN al
    /// usuario: mover geometria ajena no puede ser invisible.
    #[test]
    fn un_pdf_con_un_vertice_a_un_pelo_avisa_de_la_reparacion() {
        let contenido = concat!(
            "0 0 0 RG [] 0 d\n",
            "0 0 m 100 0 l 100 100 l 0 100 l 0 0 l S\n",
            "1 0 0 RG\n",
            "0 40 m 100 40 l S\n",
            "0 90 m 50 40.03 l 100 90 l S\n",
        );
        let (_doc, _prefs, note) =
            parse_incoming_bytes(&pdf_de(contenido), IncomingKind::Pattern).expect("importa");
        let n = note.expect("se avisa");
        assert!(
            n.contains("partidos en un vertice que caia a un pelo") && n.contains("0.030"),
            "el aviso dice cuantos y cuanto se movio: {n}"
        );
    }

    /// GARANTIZA que una auxiliar gris en un vertice bloqueante se SENALA con su
    /// posicion y se dice que no se hizo pliegue.
    #[test]
    fn un_pdf_con_una_auxiliar_en_un_vertice_bloqueante_dice_donde() {
        let contenido = concat!(
            "0 0 0 RG [] 0 d\n",
            "0 0 m 100 0 l 100 100 l 0 100 l 0 0 l S\n",
            "1 0 0 RG\n",
            "10 10 m 50 50 l S\n",
            "90 20 m 50 50 l S\n",
            "40 90 m 50 50 l S\n",
            "0 0 0 0.5 K\n",
            "50 50 m 50 20 l S\n",
        );
        let (_doc, _prefs, note) =
            parse_incoming_bytes(&pdf_de(contenido), IncomingKind::Pattern).expect("importa");
        let n = note.expect("se avisa");
        assert!(
            n.contains("BLOQUEA")
                && n.contains("(50.0, 50.0)")
                && n.contains("no se han convertido"),
            "el aviso localiza el vertice y dice que la auxiliar no es pliegue: {n}"
        );
    }

    /// GARANTIZA la via BINARIA: un PNG no es texto, asi que no puede pasar por
    /// el olfateo de caracteres. Se reconoce por su firma de bytes y se enruta
    /// al importador de imagenes; aqui se comprueba con un PNG roto, porque lo
    /// que se prueba es el ENRUTADO, no la decodificacion.
    #[test]
    fn un_png_va_al_importador_de_imagenes() {
        let mut bytes = vec![0x89u8, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
        bytes.extend_from_slice(&[0u8; 32]);
        let err = parse_incoming_bytes(&bytes, IncomingKind::Pattern)
            .expect_err("un PNG roto no importa");
        assert!(err.contains("PNG"), "el error viene del importador de imagenes: {err}");
    }

    /// GARANTIZA que abrir la via binaria NO cambia el camino de siempre: unos
    /// bytes que son texto valido siguen yendo al olfateo por contenido.
    #[test]
    fn el_texto_sigue_yendo_por_el_camino_de_siempre() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <polygon points="0,0 4,0 4,4 0,4" stroke="black"/>
            <line x1="2" y1="0" x2="2" y2="4" stroke="#ff0000"/>
        </svg>"##;
        let (doc, _prefs, _note) = parse_incoming_bytes(svg.as_bytes(), IncomingKind::Pattern)
            .expect("el texto entra igual que antes");
        assert_eq!(doc.paper_extent(), (4.0, 4.0));
    }

    /// GARANTIZA que un SVG se reconoce por CONTENIDO y entra como patron
    /// editable. En el pegado de wasm no hay nombre de fichero, asi que la
    /// extension no existe: el olfateo es lo unico que puede decidir.
    #[test]
    fn pegar_svg_sin_fichero_se_reconoce_por_contenido() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <polygon points="0,0 4,0 4,4 0,4" stroke="black"/>
            <line x1="2" y1="0" x2="2" y2="4" stroke="#ff0000"/>
        </svg>"##;
        let (doc, _prefs, _note) =
            parse_incoming(svg, IncomingKind::Pattern).expect("un SVG pegado entra como patron");
        assert_eq!(doc.paper_extent(), (4.0, 4.0), "el poligono negro es el papel");
        let cp = doc.to_crease_pattern().expect("el documento planariza");
        assert!(
            cp.creases.iter().any(|c| c.assignment == engine::cp::CreaseAssignment::Mountain),
            "la recta roja llega como montana"
        );
    }

    /// GARANTIZA que los avisos del importador de SVG tampoco se tragan: una
    /// curva descarta su path y el usuario tiene que ENTERARSE, o creera que
    /// el patron entro completo.
    #[test]
    fn los_avisos_del_svg_llegan_a_la_barra_de_estado() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <polygon points="0,0 4,0 4,4 0,4" stroke="black"/>
            <path d="M 0 0 C 1 1 2 2 3 0" stroke="#ff0000"/>
        </svg>"##;
        let (_doc, _prefs, note) = parse_incoming(svg, IncomingKind::Pattern).expect("entra");
        let n = note.expect("hay avisos que dar");
        assert!(n.contains("curvo"), "que hay un pliegue curvo se dice: {n}");
    }

    /// GARANTIZA que NINGÚN aviso del import se traga por el camino. Las
    /// specs que los crearon se titulan «sin rejilla es un resultado
    /// OBSERVABLE, nunca fingido» y «se reporta, nunca es silencioso», y esa
    /// promesa es hacia QUIEN IMPORTA: una nota emitida por la librería y
    /// descartada en la UI es silencio con pasos extra. Sin esto, un patrón
    /// a 22.5° abre sin rejilla (ADR-0006) y el usuario cree que la rejilla
    /// está rota, en vez de leer por qué.
    #[test]
    fn ningun_aviso_del_import_se_traga() {
        // `.cp` con: contorno válido, una línea MALFORMADA (4 tokens), un
        // código 9 (CUT_MODEL) y un pliegue en tan(22.5°) = sqrt(2)-1, que
        // no cae en ninguna fracción acotada.
        let t = (22.5_f64).to_radians().tan();
        let cp_text = format!(
            "1 0 0 1 0
1 1 0 1 1
1 1 1 0 1
1 0 1 0 0
2 0 0 1
9 0 0 1 1
2 0 0 1 {t}
"
        );
        let (_doc, _prefs, note) = parse_incoming(&cp_text, IncomingKind::Pattern)
            .expect("el .cp tolerante importa pese a la línea rota");
        let n = note.expect("hay avisos que dar");

        assert!(n.contains("malformada"), "la línea rota se dice: {n}");
        assert!(n.contains("código 9"), "el corte del modelo plegado se dice: {n}");
        assert!(
            n.contains("sin rejilla"),
            "el límite del ADR-0006 se DICE, no se deja adivinar: {n}"
        );
    }

    // ---- P3b/P3c: la nota de «sin rejilla» se lee como texto de usuario ----

    const JERGA: [&str; 5] = ["denominador", "tolerancia", "ADR-", "m.c.m.", "  "];

    /// El `.cp` a 22,5° de `ningun_aviso_del_import_se_traga`: ningun pliegue cae en una
    /// fraccion acotada del papel.
    fn cp_a_22_5_grados() -> String {
        let t = (22.5_f64).to_radians().tan();
        format!("1 0 0 1 0\n1 1 0 1 1\n1 1 1 0 1\n1 0 1 0 0\n2 0 0 1 1\n2 0 0 1 {t}\n")
    }

    /// La rejilla que VERA el editor al adoptar el documento (la que lleva la nota).
    fn rejilla_aplicada(doc: &EditorDocument) -> (u32, u32) {
        let mut copia = doc.clone();
        ensure_usable_grid(&mut copia);
        let f = copia.grid_families();
        (f.vertical, f.horizontal)
    }

    #[test]
    fn la_nota_de_sin_rejilla_no_lleva_jerga_ni_espacios_dobles_y_dice_la_rejilla_real() {
        let (doc, _prefs, note) =
            parse_incoming(&cp_a_22_5_grados(), IncomingKind::Pattern).expect("importa");
        let n = note.expect("se avisa");
        for jerga in JERGA {
            assert!(!n.contains(jerga), "«{jerga}» en el texto de usuario: {n}");
        }
        assert!(n.contains("Este patrón no encaja en una rejilla regular"), "{n}");
        let (v, h) = rejilla_aplicada(&doc);
        assert!(n.contains(&format!("rejilla de ayuda de {v}×{h}")), "N = {v}×{h}: {n}");
        assert!(n.contains("no es la suya"), "{n}");
    }

    /// Triangulacion: otra escala, otro N; y el N de uno NO es el del otro.
    #[test]
    fn otra_escala_otro_n_en_la_nota() {
        // Siete pliegues verticales cada 1,2517 sobre un papel de 10: la mediana del
        // espaciado da 8 divisiones y ninguna fraccion acotada los describe.
        let xs: Vec<f64> = (1..=7).map(|k| 1.2517 * f64::from(k)).collect();
        let mut vertices = String::from("[0,0],[10,0],[10,10],[0,10]");
        let mut aristas = String::from("[0,1],[1,2],[2,3],[3,0]");
        let mut asignacion = String::from(r#""B","B","B","B""#);
        for (i, x) in xs.iter().enumerate() {
            vertices.push_str(&format!(",[{x},0],[{x},10]"));
            aristas.push_str(&format!(",[{},{}]", 4 + 2 * i, 5 + 2 * i));
            asignacion.push_str(r#","M""#);
        }
        let fold_text = format!(
            r#"{{"vertices_coords":[{vertices}],"edges_vertices":[{aristas}],"edges_assignment":[{asignacion}]}}"#
        );
        let (doc_a, _, nota_a) = parse_incoming(&fold_text, IncomingKind::Pattern).unwrap();
        let (doc_b, _, nota_b) =
            parse_incoming(&cp_a_22_5_grados(), IncomingKind::Pattern).unwrap();
        let (nota_a, nota_b) = (nota_a.expect("aviso a"), nota_b.expect("aviso b"));
        let (a, b) = (rejilla_aplicada(&doc_a), rejilla_aplicada(&doc_b));
        assert_ne!(a, b, "las dos fixtures deben dar rejillas distintas para triangular");
        assert!(nota_a.contains(&format!("rejilla de ayuda de {}×{}", a.0, a.1)), "{nota_a}");
        assert!(nota_b.contains(&format!("rejilla de ayuda de {}×{}", b.0, b.1)), "{nota_b}");
        assert!(!nota_a.contains(&format!("de {}×{}", b.0, b.1)), "{nota_a}");
    }

    /// El texto aprobado, palabra por palabra, para N distinto (la funcion es pura).
    #[test]
    fn la_nota_de_escala_es_el_texto_aprobado_con_la_rejilla_dada() {
        let f =
            |v, h| editor_core::document::GridFamilies { vertical: v, horizontal: h, diag45: 0 };
        let esperado = |n: &str| {
            format!(
                "Este patrón no encaja en una rejilla regular: sus pliegues no caen en divisiones iguales del papel (es lo normal con ángulos como 22,5° o con diseños de árbol). Hemos puesto una rejilla de ayuda de {n} a la escala del patrón; no es la suya, y puedes cambiarla en el panel Rejilla. El imán a extremos, cruces y puntos medios funciona igual sin rejilla."
            )
        };
        assert_eq!(grid_note_for_user(f(16, 16), true), esperado("16×16"));
        assert_eq!(grid_note_for_user(f(8, 8), true), esperado("8×8"));
        assert_eq!(grid_note_for_user(f(12, 5), true), esperado("12×5"));
    }

    /// Solo fallan las diagonales: el texto aprobado por el usuario (2026-12-05), sin N.
    #[test]
    fn la_nota_de_solo_diagonales_es_el_texto_aprobado() {
        let f = editor_core::document::GridFamilies { vertical: 8, horizontal: 8, diag45: 0 };
        let n = grid_note_for_user(f, false);
        assert_eq!(
            n,
            "Las diagonales de este patrón no encajan en una rejilla regular (es lo normal con ángulos como 22,5°); la rejilla se queda sin diagonales y puedes cambiarla en el panel Rejilla. El imán a extremos, cruces y puntos medios funciona igual sin rejilla."
        );
        for jerga in JERGA {
            assert!(!n.contains(jerga), "«{jerga}»: {n}");
        }
    }

    /// Una rejilla que SI se infiere no emite la nota de «sin rejilla».
    #[test]
    fn un_patron_con_rejilla_inferida_no_lleva_la_nota_de_sin_rejilla() {
        let fold_text = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1],[0.25,0],[0.25,1],[0,0.5],[1,0.5]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0],[4,5],[6,7]],"edges_assignment":["B","B","B","B","M","V"]}"#;
        let (_doc, _prefs, note) = parse_incoming(fold_text, IncomingKind::Pattern).unwrap();
        let n = note.unwrap_or_default();
        assert!(!n.contains("rejilla regular"), "{n}");
        assert!(!n.contains("rejilla de ayuda"), "{n}");
    }

    /// GARANTIZA (tarea 5.1, Decisión 1 diferida del diseño): cuando el
    /// patrón importado NO trae un lazo Border cerrado (el caso más común
    /// de un `.cp` de la comunidad, Decisión 5 de `design.md`), la UI lo
    /// DICE — nunca en silencio (mismo criterio que Front A,
    /// `ImportNote::PaperInferred`) — como una nota que la barra de estado
    /// puede mostrar.
    #[test]
    fn papel_inferido_se_avisa_para_la_barra_de_estado() {
        // Dos medias-diagonales SIN contorno declarado: el mismo fixture de
        // `formats/tests/pattern_import_test.rs::cp_real_produce_documento_plegable`.
        let cp_text = "2 0.5 0.5 0.0 0.0\n3 0.5 0.5 1.0 1.0\n";
        let (_doc, _prefs, note) = parse_incoming(cp_text, IncomingKind::Pattern)
            .expect(".cp sin Border importa igual, con la caja envolvente");
        assert!(
            note.is_some_and(|n| n.contains("papel inferido") || n.contains("caja envolvente")),
            "sin lazo Border, el aviso de papel inferido MUST llegar a la UI"
        );
    }

    /// GARANTIZA: un `.cp` con dos hojas separadas abre la mayor y la ventana
    /// dice que ha dejado la otra fuera (y no que el papel es inferido).
    #[test]
    fn un_archivo_con_dos_hojas_avisa_de_la_que_deja_fuera() {
        let hoja = |x: f64, lado: f64| {
            let (a, b, m) = (x, x + lado, x + 0.5 * lado);
            format!(
                "1 {a} 0 {m} 0\n1 {m} 0 {b} 0\n1 {b} 0 {b} {lado}\n1 {b} {lado} {m} {lado}\n\
                 1 {m} {lado} {a} {lado}\n1 {a} {lado} {a} 0\n2 {m} 0 {m} {lado}\n"
            )
        };
        let texto = hoja(-3.0, 2.0) + &hoja(0.0, 4.0);
        let (doc, _prefs, note) = parse_incoming(&texto, IncomingKind::Pattern).unwrap();
        assert_eq!(doc.paper_extent(), (4.0, 4.0));
        assert_eq!(doc.len(), 1);
        let n = note.expect("se avisa");
        assert!(n.contains("2 hojas separadas") && n.contains("(1 líneas)"), "{n}");
        assert!(!n.contains("papel inferido"), "{n}");
    }

    /// GARANTIZA (tarea 5.1, triangulación): con un lazo Border cerrado y
    /// declarado, NO hay nada que inferir — el aviso queda en `None`, nunca
    /// se muestra un mensaje sin motivo.
    #[test]
    fn sin_papel_inferido_no_hay_aviso() {
        let fold_text = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0]],"edges_assignment":["B","B","B","B"]}"#;
        let (_doc, _prefs, note) = parse_incoming(fold_text, IncomingKind::Pattern)
            .expect("el FOLD con Border cerrado importa en modo estricto (misma caja)");
        assert_eq!(note, None, "con Border declarado no hay papel que inferir, ni aviso que dar");
    }

    /// Un cuadrado de 4 con un nudo interior (1,1) que solo tiene dos pliegues
    /// en angulo: uno a la esquina (0,0) y otro al borde derecho (4,1). Es el
    /// 0 GDL del Bookman en pequeno.
    fn patron_con_nudo_atascado() -> engine::cp::CreasePattern {
        use engine::cp::{Crease, CreaseAssignment, CreasePattern, Vertex};
        let v = |x: f64, y: f64, b: bool| Vertex {
            position: nalgebra::Point2::new(x, y),
            is_boundary: b,
        };
        let c = |v0, v1, a| Crease { v0, v1, assignment: a, target_fold_angle: 0.0 };
        let (b, m, va) =
            (CreaseAssignment::Border, CreaseAssignment::Mountain, CreaseAssignment::Valley);
        CreasePattern {
            vertices: vec![
                v(0.0, 0.0, true),
                v(4.0, 0.0, true),
                v(4.0, 4.0, true),
                v(0.0, 4.0, true),
                v(1.0, 1.0, false),
                v(4.0, 1.0, true),
            ],
            creases: vec![c(0, 1, b), c(1, 2, b), c(2, 3, b), c(3, 0, b), c(0, 4, m), c(4, 5, va)],
            faces: Vec::new(),
        }
    }

    /// GARANTIZA que un import PNG con vertices de grado 2 en angulo AVISA
    /// diciendo cuantos son y DONDE (coordenadas de papel), y deja el detalle
    /// estructurado para el dialogo que enfoca el lienzo.
    #[test]
    fn los_vertices_que_bloquean_el_plegado_se_avisan_con_su_posicion() {
        let (_doc, _prefs, note, info) =
            document_from_pattern_localizando(&patron_con_nudo_atascado(), None, Vec::new(), true)
                .expect("importa");
        let note = note.expect("debe haber aviso");
        assert!(
            note.contains("Faltan pliegues: 1 vértice(s) con 2 pliegues en ángulo")
                && note.contains("(1.0, 1.0)"),
            "el aviso debe decir cuantos y donde: {note}"
        );
        let info = info.expect("detalle localizable");
        assert_eq!(info.items.len(), 1);
        let (_, pos) = &info.items[0];
        let (x, y) = pos.expect("con posicion de papel");
        assert!((x - 1.0).abs() < 1e-6 && (y - 1.0).abs() < 1e-6, "({x}, {y})");
    }

    /// GARANTIZA que sin pedirlo (FOLD, `.cp`, SVG, PDF) no hay aviso ni
    /// detalle: la deteccion es del import de PNG.
    #[test]
    fn sin_localizar_no_hay_aviso_de_vertices() {
        let (_doc, _prefs, note, info) =
            document_from_pattern_localizando(&patron_con_nudo_atascado(), None, Vec::new(), false)
                .expect("importa");
        assert_eq!(note, None);
        assert!(info.is_none());
    }

    /// 10.1 — GARANTIZA: el import del cliente GUARDA el rol de cada trazo que da el
    /// registro (`PatternImport.roles`, lote 8): la línea auxiliar (código 4) de un `.cp` entra
    /// como referencia gris con rol `Reference` y «sin asignar», que es lo que «Calcular montes
    /// y valles» deja FUERA del cálculo y menciona como propuesta pendiente; el monte del
    /// archivo queda `MvReal` (el valor por defecto, que no se escribe).
    #[test]
    fn el_import_del_cliente_guarda_los_roles() {
        use editor_core::assign_plan::{assign_plan, Recalc};
        use editor_core::document::{ElementKind, FoldState, StrokeInfo};
        use engine::assignment::role::CreaseRole;
        let cp = "1 0 0 1 0\n1 1 0 1 1\n1 1 1 0 1\n1 0 1 0 0\n2 0 0 1 1\n4 0 1 1 0\n";
        let (doc, _, _) = parse_incoming(cp, IncomingKind::Pattern).expect("importa");
        let grises: Vec<_> = doc
            .elements()
            .iter()
            .filter(|e| matches!(e.kind, ElementKind::Reference { .. }))
            .collect();
        assert_eq!(grises.len(), 1, "la línea auxiliar es una referencia");
        assert_eq!(
            grises[0].info,
            StrokeInfo {
                role: CreaseRole::Reference,
                fold: FoldState::Unassigned,
                computed: false
            }
        );
        let monte = doc
            .elements()
            .iter()
            .find(|e| matches!(e.kind, ElementKind::Crease { .. }))
            .expect("el monte");
        assert_eq!(monte.info, StrokeInfo::default(), "M/V real del archivo");
        let plan = assign_plan(&doc, Recalc::Normal).expect("planariza");
        assert_eq!(plan.pending_references, vec![grises[0].id], "la gris queda pendiente");
    }

    /// GARANTIZA que la lista de la barra de estado se acota: con muchos
    /// vertices dice cuantos son y pone puntos suspensivos, y el detalle los
    /// lleva TODOS.
    #[test]
    fn el_aviso_acota_la_lista_pero_el_detalle_lleva_todos() {
        let pos: Vec<(f64, f64)> = (0..10).map(|i| (f64::from(i), 0.5)).collect();
        let (texto, info) = faltan_pliegues(&pos);
        assert!(texto.contains("10 vértice(s)") && texto.ends_with('…'), "{texto}");
        assert_eq!(info.items.len(), 10);
    }

    /// Papel de 4x4 con rejilla de 5x5 puntos: las rectas verticales interiores
    /// con `vertical` y las horizontales con `horizontal`. 9 cruces interiores.
    fn rejilla_con_colores(
        horizontal: engine::cp::CreaseAssignment,
        vertical: engine::cp::CreaseAssignment,
    ) -> engine::cp::CreasePattern {
        use engine::cp::{Crease, CreaseAssignment, CreasePattern, Vertex};
        let id = |i: usize, j: usize| j * 5 + i;
        let vertices = (0..25)
            .map(|k| {
                let (i, j) = (k % 5, k / 5);
                Vertex {
                    position: nalgebra::Point2::new(i as f64, j as f64),
                    is_boundary: i == 0 || i == 4 || j == 0 || j == 4,
                }
            })
            .collect();
        let mut creases = Vec::new();
        for j in 0..5 {
            for i in 0..4 {
                let borde = j == 0 || j == 4;
                let a = if borde { CreaseAssignment::Border } else { horizontal };
                creases.push(Crease {
                    v0: id(i, j),
                    v1: id(i + 1, j),
                    assignment: a,
                    target_fold_angle: 0.0,
                });
            }
        }
        for i in 0..5 {
            for j in 0..4 {
                let borde = i == 0 || i == 4;
                let a = if borde { CreaseAssignment::Border } else { vertical };
                creases.push(Crease {
                    v0: id(i, j),
                    v1: id(i, j + 1),
                    assignment: a,
                    target_fold_angle: 0.0,
                });
            }
        }
        CreasePattern { vertices, creases, faces: Vec::new() }
    }

    /// GARANTIZA el aviso de colores que no son montana/valle: 9 de 9 cruces
    /// 2M+2V (cada recta de un solo color) lo disparan, en TODOS los caminos
    /// (sin pedir localizar).
    #[test]
    fn colores_de_tipo_avisan_de_maekawa() {
        use engine::cp::CreaseAssignment::{Mountain, Valley};
        let (_doc, _prefs, note, _info) = document_from_pattern_localizando(
            &rejilla_con_colores(Mountain, Valley),
            None,
            Vec::new(),
            false,
        )
        .expect("importa");
        let n = note.expect("debe avisar");
        assert!(n.contains("9 de 9 vértices incumplen Maekawa"), "{n}");
        assert!(n.contains("TIPOS de pliegue"), "{n}");
        assert!(!n.contains("número impar"), "{n}");
    }

    /// AVISO ÚNICO (decisión del usuario, 2026-11-18): de «estos colores no son
    /// montaña/valle» queda solo este aviso genérico, válido para todos los formatos, y
    /// dice QUÉ HACER: la acción «Calcular montes y valles» del editor. La nota propia
    /// del PDF no se muestra (ver `formats::importers`).
    #[test]
    fn aviso_unico_de_asignacion() {
        use engine::cp::CreaseAssignment::{Mountain, Valley};
        let avisos = avisos_de_asignacion(&rejilla_con_colores(Mountain, Valley));
        assert_eq!(avisos.len(), 1, "un solo aviso: {avisos:?}");
        assert!(avisos[0].contains("«Calcular montes y valles»"), "{}", avisos[0]);
    }

    /// GARANTIZA que un patron correcto (el de pocos vertices, bien asignado)
    /// no dispara ninguno de los dos avisos: bajo 8 vertices evaluados no se
    /// juzga, y ni un grado par ni uno impar dan aviso de impares.
    #[test]
    fn un_patron_correcto_no_avisa_de_asignacion() {
        let (_doc, _prefs, note, _info) =
            document_from_pattern_localizando(&patron_con_nudo_atascado(), None, Vec::new(), false)
                .expect("importa");
        assert_eq!(note, None);
        let cp = patron_con_nudo_atascado();
        assert!(avisos_de_asignacion(&cp).is_empty());
    }

    /// GARANTIZA el aviso de los vertices de grado impar, con su posicion.
    #[test]
    fn un_vertice_impar_avisa_con_su_posicion() {
        use engine::cp::{Crease, CreaseAssignment, CreasePattern, Vertex};
        let v = |x: f64, y: f64, b: bool| Vertex {
            position: nalgebra::Point2::new(x, y),
            is_boundary: b,
        };
        let c = |v0, v1, a| Crease { v0, v1, assignment: a, target_fold_angle: 0.0 };
        let b = CreaseAssignment::Border;
        let cp = CreasePattern {
            vertices: vec![
                v(0.0, 0.0, true),
                v(4.0, 0.0, true),
                v(4.0, 4.0, true),
                v(0.0, 4.0, true),
                v(0.0, 2.0, true),
                v(2.0, 2.0, false),
            ],
            creases: vec![
                c(0, 1, b),
                c(1, 2, b),
                c(2, 3, b),
                c(3, 4, b),
                c(4, 0, b),
                c(4, 5, CreaseAssignment::Mountain),
            ],
            faces: Vec::new(),
        };
        let avisos = avisos_de_asignacion(&cp);
        assert_eq!(avisos.len(), 1, "{avisos:?}");
        assert!(
            avisos[0].contains("1 vértice(s) del dibujo tienen un número impar")
                && avisos[0].contains("(2.0, 2.0)"),
            "{}",
            avisos[0]
        );
    }

    // -----------------------------------------------------------------------
    // El «documento cargado» caduca (#9)
    // -----------------------------------------------------------------------

    /// Mundo con reloj y estado, y el sistema `expire_loaded_status` registrado
    /// (su `Local` vive entre ejecuciones).
    fn world_con_reloj() -> (World, bevy::ecs::system::SystemId) {
        let mut world = World::new();
        world.init_resource::<FileStatusRes>();
        world.insert_resource(Time::<()>::default());
        let id = world.register_system(expire_loaded_status);
        (world, id)
    }

    fn avanza(world: &mut World, id: bevy::ecs::system::SystemId, segundos: f32) {
        world.resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(segundos));
        world.run_system(id).unwrap();
    }

    /// GARANTIZA (#9): el «documento cargado» desaparece a los 8 s, no antes.
    #[test]
    fn loaded_status_expires_after_8s() {
        let (mut world, id) = world_con_reloj();
        world.resource_mut::<FileStatusRes>().0 = Some(loaded_message(None));
        avanza(&mut world, id, 0.0);
        avanza(&mut world, id, 7.0);
        assert!(world.resource::<FileStatusRes>().0.is_some(), "a los 7 s sigue");
        avanza(&mut world, id, 1.5);
        assert_eq!(world.resource::<FileStatusRes>().0, None, "a los 8,5 s caducó");
    }

    /// GARANTIZA (#9): un ERROR no caduca (lo transitorio es el «cargado»), y un
    /// mensaje de cargado NUEVO reinicia la cuenta.
    #[test]
    fn errors_are_kept_and_a_new_loaded_message_restarts_the_clock() {
        let (mut world, id) = world_con_reloj();
        world.resource_mut::<FileStatusRes>().0 = Some("no se pudo abrir: roto".to_string());
        avanza(&mut world, id, 0.0);
        avanza(&mut world, id, 60.0);
        assert!(world.resource::<FileStatusRes>().0.is_some(), "el error se conserva");

        world.resource_mut::<FileStatusRes>().0 = Some(loaded_message(None));
        avanza(&mut world, id, 0.0);
        avanza(&mut world, id, 6.0);
        world.resource_mut::<FileStatusRes>().0 = Some(loaded_message(Some("papel 2x1".into())));
        avanza(&mut world, id, 0.0);
        avanza(&mut world, id, 6.0);
        assert!(
            world.resource::<FileStatusRes>().0.is_some(),
            "el mensaje nuevo reinició la cuenta"
        );
    }

    /// E.3: el mensaje empieza por mayúscula («Documento cargado»), como el resto de
    /// la interfaz, y sigue caducando (empieza por el prefijo).
    #[test]
    fn loaded_message_starts_with_a_capital() {
        assert_eq!(loaded_message(None), "Documento cargado");
        assert_eq!(loaded_message(Some("papel 2x1".into())), "Documento cargado — papel 2x1");
    }

    /// GARANTIZA (#9): el mensaje ya no manda a una tecla que el usuario no pidió.
    #[test]
    fn loaded_message_does_not_mention_the_e_key() {
        for m in [loaded_message(None), loaded_message(Some("nota".into()))] {
            assert!(m.starts_with(LOADED_PREFIX), "{m}");
            assert!(!m.contains("tecla E"), "{m}");
        }
    }

    // -----------------------------------------------------------------------
    // Importar lleva al editor 2D
    // -----------------------------------------------------------------------

    const FOLD_CUADRADO: &str = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0]],"edges_assignment":["B","B","B","B"]}"#;

    /// Mundo con el usuario en el VISOR 3D, el estado de partida del reporte.
    fn world_en_el_visor() -> World {
        use crate::app::ViewTransitionRes;
        use crate::editor_ui::{EditorStageRes, EditorViewRes};
        use crate::view_transition::ViewTransition;
        let mut world = World::new();
        world.init_resource::<FilePickRes>();
        world.init_resource::<ImportAlertRes>();
        world.init_resource::<EditorDocumentRes>();
        world.init_resource::<EditorHistoryRes>();
        world.init_resource::<EditorSelectionRes>();
        world.init_resource::<EditorViewRes>();
        world.init_resource::<EditorFeedbackRes>();
        world.init_resource::<FileStatusRes>();
        world.init_resource::<EditorRejectionRes>();
        world.init_resource::<EditorStageRes>();
        // `new` arranca asentada en 3D.
        world.insert_resource(ViewTransitionRes(ViewTransition::new(0.3)));
        world.resource_mut::<EditorStageRes>().0.to_viewer();
        world
    }

    fn en_editor_2d(world: &World) -> bool {
        use crate::app::ViewTransitionRes;
        use crate::editor_ui::EditorStageRes;
        use crate::view_transition::ViewMode;
        use editor_core::stage::DesignStage;
        world.resource::<EditorStageRes>().0.current() == DesignStage::Pattern
            && world.resource::<ViewTransitionRes>().0.target() == ViewMode::TwoD
    }

    /// GARANTIZA: un patrón elegido en el selector del navegador, estando en el
    /// visor 3D, lleva al editor 2D (fase Patrón) para verlo.
    #[test]
    fn importar_un_patron_desde_el_visor_lleva_al_editor_2d() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = world_en_el_visor();
        world.resource::<FilePickRes>().sender.send(elegido(FOLD_CUADRADO.as_bytes())).unwrap();
        world.run_system_once(poll_picked_file).unwrap();
        assert!(en_editor_2d(&world), "tras importar hay que estar en el editor 2D");
    }

    /// Mundo listo para `handle_file_actions`, con un pliegue dibujado si
    /// `con_trabajo`.
    fn world_de_archivo(con_trabajo: bool) -> World {
        use crate::file_io::{FileActionRes, NewProjectConfirmRes, PasteImportRes};
        use engine::planar::SegmentAssignment;
        let mut world = world_en_el_visor();
        world.init_resource::<FileActionRes>();
        world.init_resource::<NewProjectConfirmRes>();
        world.init_resource::<PasteImportRes>();
        if con_trabajo {
            let mut doc = world.resource_mut::<EditorDocumentRes>();
            doc.0.add_crease((0.1, 0.1), (0.4, 0.3), SegmentAssignment::Mountain).unwrap().unwrap();
            assert!(!doc.0.is_empty());
        }
        world
    }

    fn lanzar(world: &mut World, accion: FileAction) {
        use bevy::ecs::system::RunSystemOnce;
        world.resource_mut::<FileActionRes>().0 = Some(accion);
        world.run_system_once(handle_file_actions).unwrap();
    }

    /// GARANTIZA: la decisión es el criterio de «vacío» del autoguardado.
    #[test]
    fn la_confirmacion_solo_se_pide_con_trabajo() {
        let vacio = EditorDocument::default();
        assert!(!needs_new_project_confirmation(&vacio));
        let mut con = EditorDocument::default();
        con.add_crease((0.1, 0.1), (0.4, 0.3), engine::planar::SegmentAssignment::Mountain)
            .unwrap();
        assert!(needs_new_project_confirmation(&con));
    }

    /// GARANTIZA (el bug): «Proyecto nuevo» con pliegues NO descarta nada; abre
    /// la confirmación y el documento queda intacto (así el autoguardado no
    /// tiene un vacío que escribir encima del trabajo).
    #[test]
    fn proyecto_nuevo_con_pliegues_pide_confirmacion_y_no_descarta() {
        let mut world = world_de_archivo(true);
        let antes = world.resource::<EditorDocumentRes>().0.clone();
        lanzar(&mut world, FileAction::NewProject);
        assert_eq!(world.resource::<EditorDocumentRes>().0, antes, "documento intacto");
        assert!(world.resource::<NewProjectConfirmRes>().0, "diálogo abierto");
    }

    /// GARANTIZA: con el documento vacío se empieza directo, sin preguntar.
    #[test]
    fn proyecto_nuevo_con_documento_vacio_empieza_directo() {
        let mut world = world_de_archivo(false);
        lanzar(&mut world, FileAction::NewProject);
        assert!(!world.resource::<NewProjectConfirmRes>().0, "sin diálogo");
        assert_eq!(
            world.resource::<FileStatusRes>().0.as_deref(),
            Some("proyecto nuevo"),
            "empezó"
        );
    }

    /// GARANTIZA: «Cancelar» cierra el diálogo y deja el documento intacto.
    #[test]
    fn cancelar_deja_el_documento_intacto() {
        let mut world = world_de_archivo(true);
        let antes = world.resource::<EditorDocumentRes>().0.clone();
        lanzar(&mut world, FileAction::NewProject);
        lanzar(&mut world, FileAction::NewProjectCancel);
        assert_eq!(world.resource::<EditorDocumentRes>().0, antes);
        assert!(!world.resource::<NewProjectConfirmRes>().0, "diálogo cerrado");
    }

    /// GARANTIZA: «Descartar y empezar» deja el documento vacío y cierra.
    #[test]
    fn descartar_vacia_el_documento() {
        let mut world = world_de_archivo(true);
        lanzar(&mut world, FileAction::NewProject);
        lanzar(&mut world, FileAction::NewProjectDiscard);
        assert!(world.resource::<EditorDocumentRes>().0.is_empty());
        assert!(!world.resource::<NewProjectConfirmRes>().0, "diálogo cerrado");
    }

    /// GARANTIZA: mientras el diálogo está abierto el autoguardado no
    /// sobrescribe con un vacío (el documento sigue siendo el del trabajo).
    #[test]
    fn el_autoguardado_no_ve_un_vacio_mientras_se_confirma() {
        let mut world = world_de_archivo(true);
        lanzar(&mut world, FileAction::NewProject);
        assert!(!world.resource::<EditorDocumentRes>().0.is_empty());
    }

    /// GARANTIZA: un `NewProjectDiscard` suelto (sin diálogo abierto) no
    /// destruye nada: solo vale como respuesta al diálogo.
    #[test]
    fn descartar_sin_dialogo_abierto_no_hace_nada() {
        let mut world = world_de_archivo(true);
        lanzar(&mut world, FileAction::NewProjectDiscard);
        assert!(!world.resource::<EditorDocumentRes>().0.is_empty());
    }

    /// GARANTIZA: un import que FALLA no cambia de vista.
    #[test]
    fn un_import_fallido_no_cambia_de_vista() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = world_en_el_visor();
        world.resource::<FilePickRes>().sender.send(elegido(b"esto no es un patron")).unwrap();
        world.run_system_once(poll_picked_file).unwrap();
        assert!(!en_editor_2d(&world));
        assert!(world.resource::<FileStatusRes>().0.is_some(), "el fallo se avisa");
    }

    // ── Lote A: la alerta explícita, el nombre como pista y las notas visibles ──

    /// Un cuadrado de .cp con su diagonal perdido entre notas: 5 de 11 líneas son pliegues
    /// (< 50 %), así que `detect` no lo reconoce como .cp, pero SÍ lo es si se abre a la
    /// fuerza.
    const TEXTO_CP_MEZCLADO: &str = "1 0 0 1 0\n1 1 0 1 1\n1 1 1 0 1\n1 0 1 0 0\n2 0 0 1 1\nnota 1\nnota 2\nnota 3\nnota 4\nnota 5\nnota 6\n";

    /// Lo que el selector entrega por el canal: nombre vacío (sin pista) y los bytes.
    fn elegido(bytes: &[u8]) -> Result<OpenedFile, String> {
        Ok(OpenedFile { name: String::new(), bytes: bytes.to_vec() })
    }

    #[test]
    fn el_nombre_del_archivo_sale_de_la_ruta_de_windows_y_de_unix() {
        assert_eq!(file_name_of("C:\\Users\\yo\\patron.cp"), "patron.cp");
        assert_eq!(file_name_of("/home/yo/patron.fold"), "patron.fold");
        assert_eq!(file_name_of("suelto.svg"), "suelto.svg");
        assert_eq!(file_name_of("mezcla/de\\ambas.pdf"), "ambas.pdf");
    }

    /// F3.1: el nombre llega a `detect` como pista. Un binario sin firma solo se
    /// reconoce como Orihime por su extensión: sin el nombre sería «binario no
    /// reconocido».
    #[test]
    fn el_nombre_del_archivo_llega_a_detect_como_pista() {
        let orh = OpenedFile {
            name: "a.orh".into(),
            bytes: vec![0x00, 0x13, 0x37, 0x42, 0xFF, 0xFE, 0x80, 0x81],
        };
        let con = import_picked(&orh, IncomingKind::Pattern).expect_err("no importa");
        es_alerta(&con, "Orihime");
        let sin = OpenedFile { name: String::new(), ..orh };
        let sin = import_picked(&sin, IncomingKind::Pattern).expect_err("no importa");
        assert!(sin.to_string().contains("no reconocido"), "{sin}");
    }

    /// La alerta lleva el nombre del archivo para el diálogo.
    #[test]
    fn la_alerta_del_selector_lleva_el_nombre_del_archivo() {
        let f = OpenedFile { name: "foto.jpg".into(), bytes: JPEG.to_vec() };
        let ImportFailure::Alert(a) = import_picked(&f, IncomingKind::Pattern).expect_err("falla")
        else {
            panic!("un JPG es una alerta");
        };
        assert_eq!(a.file.as_deref(), Some("foto.jpg"));
    }

    /// F3.6: un texto sin forma reconocible YA NO se abre como `.cp` en silencio: sale la
    /// alerta, con el botón «Abrir igualmente», aunque UNA de sus líneas parezca un pliegue.
    #[test]
    fn un_texto_sin_forma_de_cp_ya_no_se_abre_en_silencio() {
        let texto = TEXTO_CP_MEZCLADO;
        let ImportFailure::Alert(a) =
            import_bytes_con_nombre(texto.as_bytes(), IncomingKind::Pattern, None)
                .expect_err("sale la alerta")
        else {
            panic!("una alerta, no un error");
        };
        assert_eq!(a.force_cp.as_deref(), Some(texto.as_bytes()));
    }

    /// Un `.cp` válido sigue abriendo directo, sin diálogo.
    #[test]
    fn un_cp_valido_sigue_abriendo_directo() {
        let cp = "1 0 0 1 0\n1 1 0 1 1\n1 1 1 0 1\n1 0 1 0 0\n";
        assert!(import_bytes_con_nombre(cp.as_bytes(), IncomingKind::Pattern, None).is_ok());
    }

    /// F3.6: abrir igualmente como `.cp` abre y AVISA de que se revise.
    #[test]
    fn abrir_igualmente_como_cp_abre_y_avisa_de_revisar() {
        let texto = TEXTO_CP_MEZCLADO;
        let (_, _, note, _) = import_forced_cp(texto.as_bytes()).expect("abre a la fuerza");
        let note = note.expect("hay aviso");
        assert!(note.contains("revisa el resultado"), "{note}");
    }

    /// Sin ni un pliegue no hay nada que abrir a la fuerza: se dice, no se abre vacío.
    #[test]
    fn abrir_igualmente_sin_pliegues_dice_que_no_es_un_cp() {
        let e = import_forced_cp(b"hola mundo, nada de pliegues").expect_err("no abre");
        assert!(matches!(e, ImportFailure::Error(ref m) if m.contains("no es un .cp")), "{e:?}");
    }

    /// El diálogo recibe la alerta del editor y la barra de estado conserva el motivo.
    #[test]
    fn un_import_con_alerta_abre_el_dialogo_y_deja_el_motivo_en_la_barra() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = world_en_el_visor();
        world.resource::<FilePickRes>().sender.send(elegido(&JPEG)).unwrap();
        world.run_system_once(poll_picked_file).unwrap();
        assert!(world.resource::<ImportAlertRes>().is_open(), "el diálogo se abre");
        let barra = world.resource::<FileStatusRes>().0.clone().expect("también en la barra");
        assert!(barra.contains("JPG"), "{barra}");
    }

    /// #15: un SVG vectorizado (potrace) NO se queda solo en la barra de estado: abre el diálogo
    /// con su alerta propia, que dice qué importar en su lugar.
    #[test]
    fn un_svg_vectorizado_abre_el_dialogo() {
        use bevy::ecs::system::RunSystemOnce;
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
<g fill="#000000" stroke="none">
<path d="M80 4520 l0 -4430 4435 0 c-70 70 -126 131 -123 136 z"/>
</g>
</svg>"##;
        let mut world = world_en_el_visor();
        world.resource::<FilePickRes>().sender.send(elegido(svg.as_bytes())).unwrap();
        world.run_system_once(poll_picked_file).unwrap();
        let alertas = world.resource::<ImportAlertRes>();
        assert!(alertas.is_open(), "el diálogo se abre");
        let texto = format!("{:?}", alertas.alerts());
        assert!(texto.contains("vectorizad"), "{texto}");
    }

    /// Una malformación NO abre el diálogo: va a la barra.
    #[test]
    fn una_malformacion_no_abre_el_dialogo() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = world_en_el_visor();
        // Una malformación DENTRO de un formato soportado (FOLD con una arista a un
        // vértice que no existe); un JSON truncado sería otra cosa: `detect` lo
        // clasifica como «JSON mal formado», que es una alerta.
        let malo = br#"{"vertices_coords":[[0,0],[1,0]],"edges_vertices":[[0,5]]}"#;
        world.resource::<FilePickRes>().sender.send(elegido(malo)).unwrap();
        world.run_system_once(poll_picked_file).unwrap();
        assert!(!world.resource::<ImportAlertRes>().is_open(), "una malformación va a la barra");
        assert!(world.resource::<FileStatusRes>().0.is_some());
    }

    /// «Abrir igualmente como .cp» desde el diálogo adopta el documento en el editor.
    #[test]
    fn el_boton_de_abrir_igualmente_adopta_el_documento() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = world_de_archivo(false);
        let texto = TEXTO_CP_MEZCLADO;
        world.resource::<FilePickRes>().sender.send(elegido(texto.as_bytes())).unwrap();
        world.run_system_once(poll_picked_file).unwrap();
        assert!(world.resource::<EditorDocumentRes>().0.is_empty(), "aún no se abrió");
        world.resource_mut::<ImportAlertRes>().open_anyway(0);
        world.run_system_once(apply_forced_cp).unwrap();
        assert!(!world.resource::<EditorDocumentRes>().0.is_empty(), "ahora sí");
        let barra = world.resource::<FileStatusRes>().0.clone().expect("aviso");
        assert!(barra.contains("revisa el resultado"), "{barra}");
    }

    // ---- F3.9: las notas de calidad del import se muestran ----

    /// Una altura despreciable proyectada al plano se DICE (antes se callaba).
    #[test]
    fn la_altura_despreciable_de_un_fold_se_avisa() {
        let fold = r#"{"vertices_coords":[[0,0,0],[1,0,0],[1,1,0],[0,1,0.0001]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0]],"edges_assignment":["B","B","B","B"]}"#;
        let (_, _, note) = parse_incoming(fold, IncomingKind::Pattern).expect("importa");
        let note = note.expect("hay aviso");
        assert!(note.contains("altura"), "{note}");
    }

    /// Una imagen incrustada junto a trazos válidos se DICE.
    #[test]
    fn la_imagen_incrustada_de_un_svg_se_avisa() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
            <image href="data:image/png;base64,AAAA" width="4" height="4"/>
            <line x1="0" y1="0" x2="10" y2="0" stroke="#000000"/>
            <line x1="10" y1="0" x2="10" y2="10" stroke="#000000"/>
            <line x1="10" y1="10" x2="0" y2="10" stroke="#000000"/>
            <line x1="0" y1="10" x2="0" y2="0" stroke="#000000"/>
            <line x1="0" y1="0" x2="10" y2="10" stroke="#ff0000"/>
        </svg>"##;
        let (_, _, note) = parse_incoming(svg, IncomingKind::Pattern).expect("importa");
        let note = note.expect("hay aviso");
        assert!(note.contains("imagen"), "{note}");
    }

    // ---- F3.10: guardia I6 ----

    /// `cp::parse` solo se llama en los puntos previstos: la rama de un `.cp` detectado
    /// y «Abrir igualmente». Si otra parte del cliente parsea `.cp` por su cuenta, se
    /// salta la detección.
    #[test]
    fn cp_parse_solo_se_llama_en_los_dos_puntos_previstos() {
        fn recorrer(dir: &std::path::Path, total: &mut Vec<(String, usize)>) {
            for entrada in std::fs::read_dir(dir).expect("dir") {
                let ruta = entrada.expect("entrada").path();
                if ruta.is_dir() {
                    recorrer(&ruta, total);
                } else if ruta.extension().is_some_and(|e| e == "rs")
                    && !ruta.file_name().is_some_and(|n| n.to_string_lossy().starts_with("tests"))
                {
                    let texto = std::fs::read_to_string(&ruta).expect("lee");
                    let produccion = texto.split("mod tests {").next().unwrap_or("");
                    let n = produccion
                        .lines()
                        .filter(|l| !l.trim_start().starts_with("//"))
                        .filter(|l| l.contains("cp::parse("))
                        .count();
                    if n > 0 {
                        total.push((ruta.display().to_string(), n));
                    }
                }
            }
        }
        let mut total = Vec::new();
        recorrer(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut total);
        // Desde el registro, el cliente NO parsea `.cp`: los dos puntos previstos viven en
        // `formats::importers` (con su propia guardia).
        assert!(total.is_empty(), "el cliente llama a cp::parse: {total:?}");
    }

    // ---- Lote C: el registro es el único camino ----

    use formats::registry::{
        ImportError, ImportInput, ImportOutcome, Importer, PatternImport, Registry,
    };

    /// Un formato de juguete que SOLO existe en este test: empieza por `FAKE1`.
    struct Falso;
    impl Importer for Falso {
        fn name(&self) -> &'static str {
            "Falso de prueba"
        }
        fn kinds(&self) -> &'static [formats::detect::FormatKind] {
            &[]
        }
        fn extensions(&self) -> &'static [&'static str] {
            &["fk1"]
        }
        fn claims(&self, input: &ImportInput<'_>) -> bool {
            input.bytes.starts_with(b"FAKE1")
        }
        fn import(&self, _input: &ImportInput<'_>) -> Result<ImportOutcome, ImportError> {
            let cp =
                formats::cp::parse("1 0 0 1 0\n1 1 0 1 1\n1 1 1 0 1\n1 0 1 0 0\n2 0 0 1 1\n").cp;
            Ok(ImportOutcome::Pattern(PatternImport {
                cp,
                warnings: vec!["formato falso importado".to_string()],
                locate_blocking: false,
                roles: None,
            }))
        }
    }

    static CON_FALSO: &[&dyn Importer] = &[
        &Falso,
        &formats::importers::FoldImporter,
        &formats::importers::CpImporter,
        &formats::importers::OrigamiImporter,
    ];

    /// Pone el registro de prueba y lo quita al salir (aunque el test falle).
    struct RegistroDePrueba;
    impl RegistroDePrueba {
        fn con_falso() -> Self {
            REGISTRY_OVERRIDE.with(|c| c.set(Some(Registry::new(CON_FALSO))));
            RegistroDePrueba
        }
    }
    impl Drop for RegistroDePrueba {
        fn drop(&mut self) {
            REGISTRY_OVERRIDE.with(|c| c.set(None));
        }
    }

    /// LA prueba de escalabilidad: un formato registrado SOLO en el test se importa por el
    /// diálogo/selector del editor, el pegado, la lista de proyectos y el arrastre, y
    /// aparece en las extensiones de todos los selectores, sin tocar el cliente.
    #[test]
    fn un_formato_nuevo_entra_por_todos_los_caminos_sin_tocar_el_cliente() {
        let registro = RegistroDePrueba::con_falso();
        let bytes = b"FAKE1 un archivo de juguete";
        // Selector nativo / navegador del editor.
        let f = OpenedFile { name: "x.fk1".into(), bytes: bytes.to_vec() };
        let (_, _, nota, _) = import_picked(&f, IncomingKind::Pattern).expect("selector");
        assert!(nota.expect("aviso").contains("formato falso importado"));
        // Pegado (sin nombre).
        assert!(import_bytes_con_nombre(bytes, IncomingKind::Pattern, None).is_ok(), "pegado");
        // Lista de proyectos y arrastre.
        let Ok(IncomingPlan::Pattern(p)) = plan_incoming("x.fk1", bytes) else {
            panic!("la lista lo importa");
        };
        assert!(p.note.expect("aviso en la lista").contains("formato falso importado"));
        // Las extensiones de TODOS los selectores salen del registro.
        assert!(pattern_picker_exts().contains(&"fk1"), "selector de patrones");
        assert!(all_picker_exts().contains(&"fk1"), "lista y navegador");
        // Sin el registro de prueba, ese formato no existe.
        drop(registro);
        assert!(import_bytes_con_nombre(bytes, IncomingKind::Pattern, None).is_err());
        assert!(!pattern_picker_exts().contains(&"fk1"));
    }
}
