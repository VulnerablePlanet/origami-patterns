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
    enter_pattern_editor, EditorDocumentRes, EditorFeedbackRes, EditorHistoryRes,
    EditorRejectionRes, EditorSelectionRes, EditorStageRes, EditorViewRes, RejectionInfo,
};
use crate::editor_view::EditorView;
use crate::history::{History, DEFAULT_CAPACITY};
use editor_core::document::EditorDocument;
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
    // ORIPA) lo decide `sniff_format` por el CONTENIDO, nunca por la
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
/// (FOLD o `.cp` de ORIPA) decide [`sniff_format`] por el CONTENIDO — nunca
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
    !doc.is_empty()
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

/// Cambia a un documento en blanco y lo avisa en la barra de estado.
fn start_blank_project(
    document: &mut EditorDocumentRes,
    history: &mut EditorHistoryRes,
    selection: &mut EditorSelectionRes,
    view: &mut EditorViewRes,
    feedback: &mut EditorFeedbackRes,
    status: &mut FileStatusRes,
) {
    adopt_document(EditorDocument::default(), None, document, history, selection, view, feedback);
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
        let Some(paths) = rfd::FileDialog::new()
            .add_filter("proyectos y patrones", &["origami", "fold", "cp", "svg", "png", "pdf"])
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

    pub fn open_bytes(
        filter_name: &str,
        exts: &[&str],
        _sender: &std::sync::mpsc::Sender<Result<Vec<u8>, String>>,
    ) -> Result<Option<Vec<u8>>, String> {
        let Some(path) = rfd::FileDialog::new().add_filter(filter_name, exts).pick_file() else {
            return Ok(None);
        };
        std::fs::read(&path).map(Some).map_err(|e| e.to_string())
    }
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
    pub fn open_bytes(
        _filter_name: &str,
        exts: &[&str],
        sender: &std::sync::mpsc::Sender<Result<Vec<u8>, String>>,
    ) -> Result<Option<Vec<u8>>, String> {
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
            let Ok(lector) = web_sys::FileReader::new() else {
                let _ = canal.send(Err("el navegador no da FileReader".to_string()));
                return;
            };
            let leido = lector.clone();
            let canal_lectura = canal.clone();
            let al_cargar = Closure::<dyn FnMut()>::new(move || match leido.result() {
                Ok(buffer) => {
                    let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
                    let _ = canal_lectura.send(Ok(bytes));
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
            let (filter_name, exts): (&str, &[&str]) = match kind {
                IncomingKind::Project => ("origami", &["origami"]),
                IncomingKind::Pattern => ("patrón", &["fold", "cp", "svg", "png", "pdf"]),
            };
            // El navegador necesita saber QUE se estaba abriendo: sus bytes
            // llegan sueltos por el canal, en otra vuelta del bucle.
            pick.kind = kind;
            match platform::open_bytes(filter_name, exts, &pick.sender) {
                Ok(Some(bytes)) => match parse_incoming_bytes_localizando(&bytes, kind) {
                    Ok((doc, prefs, note, faltan)) => {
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
                    Err(e) => done(&mut status, &e),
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

/// Formato de un patrón detectado por el CONTENIDO (Fase 5, Front E,
/// Decisión 6 del diseño): con AUTORIDAD sobre cualquier extensión de
/// fichero — un `.fold` renombrado con contenido `.cp` (o viceversa) se
/// procesa por lo que CONTIENE. Es también el único despacho posible al
/// pegar en wasm (`file_windows`, más abajo): ahí no hay ni fichero ni
/// extensión de la que tirar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SniffedFormat {
    Fold,
    Cp,
    Svg,
}

/// Que formato es, MIRANDO EL CONTENIDO. Es lo unico que puede decidir en el
/// pegado de wasm, donde no hay nombre de fichero, y por eso manda sobre la
/// extension tambien cuando la hay: un `.fold` renombrado a `.cp` sigue siendo
/// un FOLD.
///
/// - `<` es XML: un SVG (o un `<?xml ...?>` delante, que empieza igual).
/// - `{` es JSON: un FOLD.
/// - un entero pequeno de primer token es un `.cp` de ORIPA (sus codigos de
///   tipo de linea van de 0 a 9).
fn sniff_format(text: &str) -> Option<SniffedFormat> {
    let trimmed = text.trim_start();
    if trimmed.starts_with("<") {
        return Some(SniffedFormat::Svg);
    }
    if trimmed.starts_with("{") {
        return Some(SniffedFormat::Fold);
    }
    trimmed
        .split_whitespace()
        .next()?
        .parse::<i64>()
        .ok()
        .filter(|code| (0..=9).contains(code))
        .map(|_| SniffedFormat::Cp)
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
        Some(n) => format!("documento cargado (tecla E para editarlo) — {n}"),
        None => "documento cargado (tecla E para editarlo)".to_string(),
    }
}

/// LA REJILLA NO DESAPARECE por cargar un archivo. Si la rejilla resuelta no
/// pinta NI UNA linea interior (todas las familias en 0 o 1: una division son
/// solo los bordes del papel) se pone una a la ESCALA de lo dibujado, y la
/// division base (la que se hereda al reencender «Sin rejilla») se alinea con ella.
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
    let visible = f.vertical > 1 || f.horizontal > 1 || f.diag45 > 0;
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

/// Parsea texto entrante como proyecto o patrón (FOLD/`.cp`, decidido por
/// [`sniff_format`] — Decisión 6 del diseño) y lo deja como documento. El
/// segundo elemento es las preferencias de vista del proyecto (`None` para
/// un patrón, que no las declara); el tercero, un aviso para la barra de
/// estado (Decisión 5.1) — `None` cuando no hay nada que decir.
fn parse_incoming(
    text: &str,
    kind: IncomingKind,
) -> Result<(EditorDocument, Option<formats::project::ViewPrefs>, Option<String>), String> {
    match kind {
        IncomingKind::Project => {
            let file = formats::project::load_project(text).map_err(|e| e.to_string())?;
            let mut document = file.document;
            ensure_visible_grid(&mut document);
            Ok((document, file.view, None))
        }
        IncomingKind::Pattern => {
            // TODOS los avisos del import llegan a la barra de estado, no
            // solo el del papel. Las specs que los crearon se titulan «sin
            // rejilla es un resultado OBSERVABLE» y «se reporta, NUNCA es
            // silencioso»: una nota emitida y descartada aquí es silencio
            // para quien importa, que es de quien hablan esas specs. Sin
            // esto, un patrón a 22.5° abre sin rejilla (ADR-0006) y el
            // usuario concluye que la rejilla está rota.
            let mut avisos: Vec<String> = Vec::new();

            let cp = match sniff_format(text) {
                Some(SniffedFormat::Fold) => {
                    let out = formats::fold::from_fold(text).map_err(|e| e.to_string())?;
                    for n in &out.notes {
                        if let editor_core::import::ImportNote::DeclaredUnit(u) = n {
                            // La unidad NO reescala nada (Front C): el
                            // documento no tiene tamaño físico y el PDF
                            // declara el IMPRESO. Se dice y decide el usuario.
                            avisos.push(format!("unidad declarada «{u}»: no se reescala"));
                        }
                    }
                    out.cp
                }
                // Sin forma reconocible (ni `{` ni un primer token entero
                // pequeño): se intenta como `.cp` de todos modos — su
                // parser es tolerante LÍNEA A LÍNEA (spec `pattern-import`)
                // y reportará cada una rota, en vez de rechazar el fichero
                // entero por un olfateo dudoso.
                Some(SniffedFormat::Svg) => {
                    let out = formats::svg_import::parse(text).map_err(|e| e.to_string())?;
                    for n in &out.notes {
                        avisos.push(match n {
                            formats::svg_import::SvgNote::CurvedPath { command } => format!(
                                "un path con curvas (comando {command}) se descarto entero: el motor no pliega curvas"
                            ),
                            formats::svg_import::SvgNote::UnknownStroke { color } => {
                                format!("trazos de color no reconocido ignorados ({color})")
                            }
                            formats::svg_import::SvgNote::UnsupportedStroke { color } => {
                                format!("trazos fuera de alcance ignorados ({color}): cortes y pliegues libres")
                            }
                            formats::svg_import::SvgNote::UnsupportedTransform { name } => {
                                format!("transformacion no soportada ({name}): la geometria puede entrar desplazada")
                            }
                            formats::svg_import::SvgNote::DashConvention => {
                                "el patron distingue por GUION: los trazos negros continuos se han leido como borde, revisa si alguno era montana".to_string()
                            }
                            formats::svg_import::SvgNote::AllBlack => {
                                "todo el patron viene en negro: no se distinguen montanas de valles (perfil de Impresion)".to_string()
                            }
                        });
                    }
                    out.cp
                }
                Some(SniffedFormat::Cp) | None => {
                    let out = formats::cp::parse(text);
                    let rotas = out
                        .notes
                        .iter()
                        .filter(|n| matches!(n, formats::cp::CpNote::MalformedLine { .. }))
                        .count();
                    let modelo = out
                        .notes
                        .iter()
                        .filter(|n| matches!(n, formats::cp::CpNote::UnsupportedCutModel { .. }))
                        .count();
                    if rotas > 0 {
                        avisos.push(format!("{rotas} línea(s) descartada(s) por malformadas"));
                    }
                    if modelo > 0 {
                        avisos.push(format!(
                            "{modelo} corte(s) del modelo plegado (código 9) ignorado(s)"
                        ));
                    }
                    out.cp
                }
            };

            document_from_pattern(&cp, avisos)
        }
    }
}

/// De un `CreasePattern` recien parseado al DOCUMENTO editable, con sus avisos.
///
/// Lo comparten los TRES caminos de patron —FOLD, `.cp` y PNG— porque lo que
/// viene despues del parseo es identico: papel por caja envolvente, rejilla
/// inferida y avisos a la barra de estado. Duplicarlo seria garantizar que un
/// dia diverjan.
fn document_from_pattern(
    cp: &engine::cp::CreasePattern,
    avisos: Vec<String>,
) -> Result<(EditorDocument, Option<formats::project::ViewPrefs>, Option<String>), String> {
    let (doc, prefs, note, _) = document_from_pattern_localizando(cp, avisos, false)?;
    Ok((doc, prefs, note))
}

/// Un documento importado, sus preferencias de vista, el aviso de la barra de
/// estado y, si se pidio, los vertices que bloquean el plegado (localizables).
type Importado =
    (EditorDocument, Option<formats::project::ViewPrefs>, Option<String>, Option<RejectionInfo>);

/// Lo mismo que [`document_from_pattern`], y si `localizar` es cierto, ademas
/// busca en el patron YA PLANARIZADO los vertices interiores con dos pliegues
/// en angulo (0 GDL: bloquean el plegado) y los devuelve como un
/// [`RejectionInfo`] con su POSICION DE PAPEL, listo para el dialogo del
/// editor que enfoca el lienzo. Se mide sobre el documento y no sobre el CP
/// crudo del importador porque el papel se traslada al importar: las
/// coordenadas que ve el usuario son las del documento.
fn document_from_pattern_localizando(
    cp: &engine::cp::CreasePattern,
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
        doc.set_grid_families(puestas);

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

        // Se avisa en cuanto FALTA UNA FAMILIA, no solo cuando cae la
        // rejilla entera: la spec emite `NoGridDetected` POR EJE, y un
        // patrón puede sacar columnas y quedarse sin filas. Quien ve un
        // eje sin snap merece saber por qué tanto como quien no ve
        // rejilla ninguna.
        //
        // Una línea por MOTIVO, no una por eje: tres ejes caídos por la
        // misma razón son un aviso, no tres.
        if !grid_notes.is_empty() {
            let mut motivos: Vec<&str> = grid_notes
                .iter()
                .map(|editor_core::grid_inference::GridNote::NoGridDetected { reason, .. }| {
                    reason.as_str()
                })
                .collect();
            motivos.sort_unstable();
            motivos.dedup();
            let alcance = if matches!(spec, editor_core::document::GridSpec::Off) {
                "sin rejilla"
            } else {
                "sin rejilla en algún eje"
            };
            // Y se dice QUE HACER. Un patron del metodo del arbol (los de Lang)
            // no cae en ninguna rejilla y nunca va a caer: sus coordenadas no son
            // fracciones del papel. Sin esta linea, el usuario lee «sin rejilla»
            // y concluye que el editor no le deja dibujar, cuando el panel de
            // Rejilla se la pone de un clic — y el snap que de verdad sirve en un
            // patron asi es el de OBJETO (extremo, interseccion, punto medio, y
            // cualquier punto sobre la linea con Ctrl), que no necesita rejilla.
            let puesta = if de_escala {
                let f = doc.grid_families();
                format!(
                    "; se deja una de {}x{} A LA ESCALA del patrón para poder dibujar (no es su rejilla:                      el patrón no cae en ninguna), ajustable en el panel Rejilla",
                    f.vertical, f.horizontal
                )
            } else {
                "; puedes poner una a mano en el panel Rejilla".to_string()
            };
            avisos.push(format!(
                "{alcance} ({}){puesta} — y el snap de extremo/intersección/punto medio funciona sin rejilla",
                motivos.join("; ")
            ));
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

    let note = (!avisos.is_empty()).then(|| avisos.join(" · "));
    Ok((doc, None, note, faltan))
}

/// Cuantas posiciones se escriben en el aviso de la barra de estado; el resto
/// se localiza desde el dialogo.
const POSICIONES_EN_EL_AVISO: usize = 6;

/// El aviso de los vertices que bloquean el plegado: el texto de la barra de
/// estado y el detalle localizable (un item por vertice, con su posicion).
fn faltan_pliegues(posiciones: &[(f64, f64)]) -> (String, RejectionInfo) {
    let n = posiciones.len();
    let mut lista: Vec<String> = posiciones
        .iter()
        .take(POSICIONES_EN_EL_AVISO)
        .map(|(x, y)| format!("({x:.1}, {y:.1})"))
        .collect();
    if n > POSICIONES_EN_EL_AVISO {
        lista.push("…".to_string());
    }
    let texto = format!(
        "Faltan pliegues: {n} vértice(s) con 2 pliegues en ángulo (bloquean el plegado) en {}",
        lista.join(", ")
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
}

/// Decide qué es un archivo entrante y, si es un patrón, lo convierte. Reutiliza el
/// camino de import del editor (`parse_incoming_bytes_localizando`: firma binaria primero, luego
/// olfateo del CONTENIDO), así que los avisos de «no soportado» son los de siempre.
///
/// Un `.origami` se reconoce por la extensión y también por el contenido (un
/// proyecto renombrado sigue siendo un proyecto). Lo que falla devuelve la causa en
/// español y NO crea nada.
pub(crate) fn plan_incoming(name: &str, bytes: &[u8]) -> Result<IncomingPlan, String> {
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
        parse_incoming_bytes_localizando(bytes, IncomingKind::Pattern)?;
    Ok(IncomingPlan::Pattern(Box::new(PatternImport { document, view, note })))
}

/// La firma de un PNG. Un binario no puede pasar por [`sniff_format`], que mira
/// caracteres: se reconoce por sus bytes.
const PNG_MAGIC: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

/// La firma de un PDF: `%PDF`.
const PDF_MAGIC: [u8; 4] = [0x25, 0x50, 0x44, 0x46];

/// La VIA BINARIA del import. Un PNG no es texto, asi que el archivo se lee
/// siempre como BYTES y aqui se decide: firma de PNG al importador de imagenes,
/// y si no, se interpreta como texto y sigue por el olfateo de siempre.
///
/// El orden importa: primero la firma binaria y luego el texto. Al reves, un
/// PNG cuyos primeros bytes fueran validos en UTF-8 acabaria en el parser
/// equivocado.
#[cfg(test)]
fn parse_incoming_bytes(
    bytes: &[u8],
    kind: IncomingKind,
) -> Result<(EditorDocument, Option<formats::project::ViewPrefs>, Option<String>), String> {
    let (doc, prefs, note, _) = parse_incoming_bytes_localizando(bytes, kind)?;
    Ok((doc, prefs, note))
}

/// [`parse_incoming_bytes`] con el cuarto elemento: los vertices que bloquean
/// el plegado, localizables en el lienzo (hoy solo el import de PNG los da).
fn parse_incoming_bytes_localizando(bytes: &[u8], kind: IncomingKind) -> Result<Importado, String> {
    if bytes.starts_with(&PDF_MAGIC) {
        let out = formats::pdf_import::parse_pdf(bytes).map_err(|e| e.to_string())?;
        let avisos = out
            .notes
            .iter()
            .map(|n| match n {
                formats::pdf_import::PdfNote::CurvedPath => {
                    "un trazo con curvas se descarto entero: el motor no pliega curvas".to_string()
                }
                formats::pdf_import::PdfNote::PrunedAnnotation { count } => format!(
                    "{count} trazo(s) sueltos ignorados (firma, pie o anotacion, no son papel)"
                ),
                formats::pdf_import::PdfNote::BorderIgnored { count } => format!(
                    "{count} trazo(s) negros cerrados ignorados: no envuelven al patron (un sello o un logotipo)"
                ),
                formats::pdf_import::PdfNote::SolidBlackAsMountain { count } => format!(
                    "{count} trazo(s) negros continuos del interior leidos como MONTANA (el fichero distingue por guion); revisalos"
                ),
                formats::pdf_import::PdfNote::DashConvention => {
                    "el patron distingue por GUION: los trazos negros continuos se han leido como borde, revisa si alguno era montana".to_string()
                }
                formats::pdf_import::PdfNote::HealedGaps { count } => format!(
                    "{count} extremo(s) pegados a su trazo vecino: microhuecos de dibujo, no del patron"
                ),
                formats::pdf_import::PdfNote::AuxiliaryIgnored { count } => format!(
                    "{count} trazo(s) GRISES ignorados: son lineas de construccion, no pliegues"
                ),
                formats::pdf_import::PdfNote::WeldedTJunction { count } => format!(
                    "{count} trazo(s) partidos donde otro pliegue moria encima: ahi ahora hay un vertice de verdad"
                ),
                formats::pdf_import::PdfNote::MergedNearbyVertices { count, longest } => format!(
                    "{count} vertice(s) fundidos con otro que tenian a un pelo (el mayor se movio {longest:.3}): eran el mismo punto dibujado dos veces"
                ),
                formats::pdf_import::PdfNote::SplitAtNearbyVertex { count, longest } => format!(
                    "{count} trazo(s) partidos en un vertice que caia a un pelo sin tocarlos (el mayor se movio {longest:.3}): ahora comparten vertice de verdad"
                ),
                formats::pdf_import::PdfNote::AuxiliaryAtBlockingVertex { positions } => {
                    let donde = positions
                        .iter()
                        .take(3)
                        .map(|(x, y)| format!("({x:.1}, {y:.1})"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let mas = positions.len().saturating_sub(3);
                    format!(
                        "{} linea(s) GRISES de construccion parten de un vertice que BLOQUEA el plegado, en {donde}{}: no se han convertido en pliegue; si el autor queria uno ahi, dibujalo tu",
                        positions.len(),
                        if mas > 0 { format!(" y {mas} mas") } else { String::new() }
                    )
                }
                formats::pdf_import::PdfNote::TrimmedOvershoot { count, longest } => format!(
                    "{count} trazo(s) recortados hasta el nudo por el que pasaban (el rabillo mayor medía {longest:.3}): estaban dibujados de mas"
                ),
                formats::pdf_import::PdfNote::AssignmentNotMountainValley { degree_four, maekawa_ok } => format!(
                    "los colores de este PDF NO son montana/valle: solo {maekawa_ok} de {degree_four} vertices de grado 4 cumplen Maekawa (3-1). Suele ser una coloracion por ESTRUCTURA (crestas, bisagras, ejes, como en los patrones de Lang): el fichero trae los pliegues pero no su asignacion, y la que ves es una lectura de los colores, no la del autor. Asi no plegara plano: pulsa «Calcular montes y valles» en el panel del editor (o asignalos a mano)"
                ),
            })
            .collect();
        return document_from_pattern_localizando(&out.cp, avisos, false);
    }
    if bytes.starts_with(&PNG_MAGIC) {
        let out = formats::raster_import::parse_png(bytes).map_err(|e| e.to_string())?;
        let avisos = out
            .notes
            .iter()
            .filter_map(|n| match n {
                formats::raster_import::RasterNote::PitchTooFine { pitch } => Some(format!(
                    "la rejilla detectada es muy fina ({pitch:.1} px por celda): la lectura de colores puede fallar"
                )),
                formats::raster_import::RasterNote::PartlyRecognized { coverage } => Some(format!(
                    "se reconocio el {:.0} % del dibujo: las lineas que no siguen la rejilla (ni rectas ni con una pendiente pequena) no se importaron; revisa el patron",
                    coverage * 100.0
                )),
                formats::raster_import::RasterNote::NoFolds => Some(
                    "no se reconocio ninguna montana ni valle: si el patron viene en blanco y negro, el color no los distingue".to_string()
                ),
                // Su texto y su localizacion los da `faltan_pliegues`, medidos
                // sobre el documento ya importado (coordenadas de papel).
                formats::raster_import::RasterNote::AngledDegreeTwo { .. } => None,
            })
            .collect();
        return document_from_pattern_localizando(&out.cp, avisos, true);
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "el archivo no es texto ni un PNG reconocible".to_string())?;
    let (doc, prefs, note) = parse_incoming(text, kind)?;
    Ok((doc, prefs, note, None))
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
    sender: std::sync::mpsc::Sender<Result<Vec<u8>, String>>,
    receiver: std::sync::Mutex<std::sync::mpsc::Receiver<Result<Vec<u8>, String>>>,
    /// Que se estaba abriendo cuando se lanzo el selector: los bytes llegan
    /// sueltos y hay que saber si son un proyecto o un patron.
    kind: IncomingKind,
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
) {
    let Ok(rx) = pick.receiver.lock() else { return };
    let Ok(mensaje) = rx.try_recv() else { return };
    drop(rx);
    match mensaje {
        // El MISMO import localizador que el dialogo nativo: en la web es por
        // aqui por donde llegan los bytes, y sin esto el aviso de los vertices
        // que bloquean no saldria justo donde mas se usa.
        Ok(bytes) => match parse_incoming_bytes_localizando(&bytes, pick.kind) {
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
            }
            Err(e) => status.0 = Some(e),
        },
        Err(e) => status.0 = Some(format!("no se pudo leer el archivo: {e}")),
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
                ui.colored_label(egui::Color32::from_rgb(230, 90, 80), e);
            }
            if ui.button("Cargar").clicked() {
                match parse_incoming(&paste.text, paste.kind) {
                    Ok((doc, prefs, note)) => {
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
                    Err(e) => paste.error = Some(e),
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
                                status.0 =
                                    Some("sesión recuperada (tecla E para editarla)".to_string());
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
            formats::project::load_project(&json).map(|f| !f.document.is_empty()).unwrap_or(false);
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

    /// S5: Safari puede abortar una descarga si se revoca su URL nada más `click()`;
    /// «Exportar todo» hace una por proyecto. Se espera lo bastante para que el
    /// navegador la haya leído y no tanto como para retener el Blob indefinidamente.
    #[test]
    fn la_url_de_descarga_se_revoca_con_retardo_suficiente_pero_acotado() {
        assert!((1_000..=10_000).contains(&REVOKE_URL_DELAY_MS), "{REVOKE_URL_DELAY_MS} ms");
    }

    /// GARANTIZA (tarea 5.3, spec `pattern-import` "despacho por contenido,
    /// no por extensión"): el primer carácter no blanco `{` se reconoce
    /// como FOLD, con espacio en blanco delante incluido (el pegado de un
    /// usuario rara vez empieza limpio en la columna 0).
    #[test]
    fn sniff_reconoce_fold_por_primer_caracter_no_blanco() {
        assert_eq!(sniff_format("{\"a\":1}"), Some(SniffedFormat::Fold));
        assert_eq!(sniff_format("\n\n  { \"a\": 1 }"), Some(SniffedFormat::Fold));
    }

    /// GARANTIZA (tarea 5.3, triangulación): sin `{` inicial, un primer
    /// token que es un entero de un dígito (el tipo `OriLine.Type` de una
    /// línea `.cp`) se reconoce como `.cp`.
    #[test]
    fn sniff_reconoce_cp_por_primer_token_entero_pequeno() {
        assert_eq!(sniff_format("2 0.0 0.0 1.0 1.0\n3 0.0 0.0 1.0 1.0\n"), Some(SniffedFormat::Cp));
    }

    /// GARANTIZA: un contenido que no empieza por `{` ni por un entero de un
    /// dígito no se reconoce como ninguno de los dos formatos — el llamador
    /// decide, esta función no adivina.
    #[test]
    fn sniff_no_reconoce_texto_sin_forma_valida() {
        assert_eq!(sniff_format("hola mundo"), None);
        assert_eq!(sniff_format(""), None);
        assert_eq!(sniff_format("   "), None);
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
            bajo.contains("escala") && bajo.contains("no es su rejilla"),
            "el aviso dice que es una ayuda de dibujo, no la rejilla del patron: {n}"
        );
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

    /// El FOLD de la grulla (Rabbit Ear), por el camino de la app: rejilla visible.
    #[test]
    fn la_grulla_importada_tiene_rejilla_visible() {
        let Ok(text) = std::fs::read_to_string(r"C:\Users\sergi\Downloads\crane.fold") else {
            eprintln!("sin crane.fold: test omitido");
            return;
        };
        let (doc, _p, _n) = parse_incoming(&text, IncomingKind::Pattern).expect("importa");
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
        assert!(n.contains("curva"), "la curva descartada se dice: {n}");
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
            document_from_pattern_localizando(&patron_con_nudo_atascado(), Vec::new(), true)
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
            document_from_pattern_localizando(&patron_con_nudo_atascado(), Vec::new(), false)
                .expect("importa");
        assert_eq!(note, None);
        assert!(info.is_none());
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
        world.resource::<FilePickRes>().sender.send(Ok(FOLD_CUADRADO.as_bytes().to_vec())).unwrap();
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
        world.resource::<FilePickRes>().sender.send(Ok(b"esto no es un patron".to_vec())).unwrap();
        world.run_system_once(poll_picked_file).unwrap();
        assert!(!en_editor_2d(&world));
        assert!(world.resource::<FileStatusRes>().0.is_some(), "el fallo se avisa");
    }
}
