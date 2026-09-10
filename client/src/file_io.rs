//! Menú Archivo, autoguardado y recuperación (Fase 6.5, parte 2).
//!
//! Adaptador de PLATAFORMA sobre el crate puro `formats` (string ↔ tipos):
//! - **Nativo**: diálogos `rfd` bloqueantes (modal estándar de escritorio) y
//!   `std::fs`; el autoguardado va a `origami-autosave.origami` junto al
//!   directorio de trabajo.
//! - **WASM** (el flujo diario): exportar = DESCARGA del navegador
//!   (Blob + anchor); abrir/importar = ventana de PEGADO (decisión
//!   documentada: cero glue async frágil — un `<input file>` asíncrono no
//!   aporta nada que un pegado no dé); el autoguardado va a localStorage.
//! - La RECUPERACIÓN al arrancar es simétrica: si hay autosave, un diálogo
//!   ofrece restaurarlo o descartarlo (nunca se restaura en silencio).
//!
//! Cargar un proyecto/FOLD RESETEA el historial con el documento cargado
//! (mismo criterio de documento-nuevo que el resto) y aplica las
//! preferencias de vista si vienen sanas.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::editor::BuildFeedback;
use crate::editor_ui::{
    EditorDocumentRes, EditorFeedbackRes, EditorHistoryRes, EditorSelectionRes, EditorViewRes,
};
use crate::editor_view::EditorView;
use crate::history::{History, DEFAULT_CAPACITY};
use editor_core::document::EditorDocument;
use formats::style::ExportProfile;

/// Clave/nombre del autoguardado en cada plataforma.
#[cfg(target_arch = "wasm32")]
const AUTOSAVE_KEY: &str = "origami-autosave";
#[cfg(not(target_arch = "wasm32"))]
const AUTOSAVE_FILE: &str = "origami-autosave.origami";
/// Segundos entre comprobaciones de autoguardado (solo escribe si cambió).
const AUTOSAVE_PERIOD_SECS: f32 = 20.0;

/// Acción del menú Archivo pendiente de ejecutar (la emite la barra de menú
/// en el pass de egui; la consume [`handle_file_actions`] en Update).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileAction {
    NewProject,
    OpenProject,
    SaveProject,
    ImportFold,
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

/// Ventana de pegado (wasm; en nativo no se usa: rfd abre diálogos reales).
#[derive(Resource, Default)]
pub struct PasteImportRes {
    pub open: bool,
    /// `true` = proyecto `.origami`; `false` = FOLD.
    pub as_project: bool,
    pub text: String,
    pub error: Option<String>,
}

/// Autoguardado pendiente de decisión del usuario (arranque con autosave).
#[derive(Resource, Default)]
pub struct RecoveryRes(pub Option<String>);

/// Acumulador del temporizador de autoguardado + último estado guardado.
#[derive(Resource, Default)]
pub struct AutosaveRes {
    elapsed: f32,
    last_saved: Option<EditorDocument>,
}

/// Mensaje de estado del último I/O (visible en la barra de estado).
#[derive(Resource, Default)]
pub struct FileStatusRes(pub Option<String>);

// ---------------------------------------------------------------------------
// Capa de plataforma
// ---------------------------------------------------------------------------

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use super::AUTOSAVE_FILE;

    /// Guarda BYTES. Es la primitiva: el PDF y el PNG son binarios, y el texto
    /// no es más que un caso particular suyo.
    pub fn save_bytes(
        suggested: &str,
        ext: &str,
        _mime: &str,
        content: &[u8],
    ) -> Result<bool, String> {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(suggested)
            .add_filter(ext, &[ext])
            .save_file()
        else {
            return Ok(false); // cancelado por el usuario: no es error
        };
        std::fs::write(&path, content).map_err(|e| e.to_string())?;
        Ok(true)
    }

    pub fn save_text(suggested: &str, ext: &str, content: &str) -> Result<bool, String> {
        save_bytes(suggested, ext, "text/plain", content.as_bytes())
    }

    pub fn open_text(ext: &str) -> Result<Option<String>, String> {
        let Some(path) = rfd::FileDialog::new().add_filter(ext, &[ext]).pick_file() else {
            return Ok(None);
        };
        std::fs::read_to_string(&path).map(Some).map_err(|e| e.to_string())
    }

    pub fn autosave_write(json: &str) {
        let _ = std::fs::write(AUTOSAVE_FILE, json);
    }

    pub fn autosave_read() -> Option<String> {
        std::fs::read_to_string(AUTOSAVE_FILE).ok()
    }

    pub fn autosave_clear() {
        let _ = std::fs::remove_file(AUTOSAVE_FILE);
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
        let _ = web_sys::Url::revoke_object_url(&url);
        Ok(true)
    }

    pub fn save_text(suggested: &str, ext: &str, content: &str) -> Result<bool, String> {
        save_bytes(suggested, ext, "text/plain;charset=utf-8", content.as_bytes())
    }

    /// En wasm no hay diálogo síncrono de apertura: el camino es la ventana
    /// de pegado (el llamador la abre al recibir `None`).
    pub fn open_text(_ext: &str) -> Result<Option<String>, String> {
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

/// Adopta un documento cargado por el camino de documento-nuevo del editor:
/// historial reseteado, selección limpia, vista aplicada (o encuadre).
#[allow(clippy::too_many_arguments)]
pub(crate) fn adopt_document(
    loaded: EditorDocument,
    view_prefs: Option<formats::project::ViewPrefs>,
    document: &mut EditorDocumentRes,
    history: &mut EditorHistoryRes,
    selection: &mut EditorSelectionRes,
    view: &mut EditorViewRes,
    feedback: &mut EditorFeedbackRes,
) {
    history.0 = History::new(loaded.clone(), DEFAULT_CAPACITY);
    selection.0.clear();
    selection.0.set_hover(None);
    view.0 = match view_prefs {
        Some(v) => Some(EditorView {
            center: v.center,
            half_extent: v.half_extent,
            // La rotación de la vista NO se persiste (no está en `ViewPrefs`):
            // un proyecto abre siempre con el papel RECTO, que es lo predecible.
            // Girar la hoja es una ayuda de trabajo del momento, no una
            // propiedad del documento.
            rotation: 0.0,
        }),
        None => Some(EditorView::reset(loaded.paper_extent())),
    };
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
    mut status: ResMut<FileStatusRes>,
) {
    let Some(act) = action.0.take() else {
        return;
    };
    let done = |s: &mut FileStatusRes, msg: &str| s.0 = Some(msg.to_string());
    match act {
        FileAction::NewProject => {
            adopt_document(
                EditorDocument::default(),
                None,
                &mut document,
                &mut history,
                &mut selection,
                &mut view,
                &mut feedback,
            );
            done(&mut status, "proyecto nuevo");
        }
        FileAction::SaveProject => {
            let json = formats::project::save_project(
                "proyecto",
                &document.0,
                view.0.map(|v| formats::project::ViewPrefs {
                    center: v.center,
                    half_extent: v.half_extent,
                }),
            );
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
        FileAction::OpenProject | FileAction::ImportFold => {
            let as_project = act == FileAction::OpenProject;
            let ext = if as_project { "origami" } else { "fold" };
            match platform::open_text(ext) {
                Ok(Some(text)) => {
                    match parse_incoming(&text, as_project, document.0.grid_divisions()) {
                        Ok((doc, prefs)) => {
                            adopt_document(
                                doc,
                                prefs,
                                &mut document,
                                &mut history,
                                &mut selection,
                                &mut view,
                                &mut feedback,
                            );
                            done(&mut status, "documento cargado (tecla E para editarlo)");
                        }
                        Err(e) => done(&mut status, &e),
                    }
                }
                // Sin diálogo síncrono (wasm) o cancelado: en wasm se abre la
                // ventana de pegado.
                Ok(None) => {
                    if cfg!(target_arch = "wasm32") {
                        paste.open = true;
                        paste.as_project = as_project;
                        paste.text.clear();
                        paste.error = None;
                    }
                }
                Err(e) => done(&mut status, &format!("no se pudo abrir: {e}")),
            }
        }
    }
}

/// Parsea texto entrante como proyecto o FOLD y lo deja como documento.
fn parse_incoming(
    text: &str,
    as_project: bool,
    grid_divisions: u32,
) -> Result<(EditorDocument, Option<formats::project::ViewPrefs>), String> {
    if as_project {
        let file = formats::project::load_project(text).map_err(|e| e.to_string())?;
        Ok((file.document, file.view))
    } else {
        // `from_fold` devuelve un `FoldOutcome { cp, notes }` (Fase 3, Front
        // C): las `notes` (p. ej. `ImportNote::DeclaredUnit`) todavía no se
        // muestran aquí — el despacho de UI para avisos de import es Front E
        // (Fase 5), pendiente.
        let fold_outcome = formats::fold::from_fold(text).map_err(|e| e.to_string())?;
        let doc =
            editor_core::import::document_from_crease_pattern(&fold_outcome.cp, grid_divisions)
                .map_err(|e| format!("el FOLD no importa como documento: {e:?}"))?;
        Ok((doc, None))
    }
}

/// Ventana de pegado (wasm) + diálogo de recuperación del autosave. Corre en
/// el pass de egui, tras los paneles del editor.
#[allow(clippy::too_many_arguments)]
pub fn file_windows(
    mut contexts: EguiContexts,
    mut paste: ResMut<PasteImportRes>,
    mut recovery: ResMut<RecoveryRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut selection: ResMut<EditorSelectionRes>,
    mut view: ResMut<EditorViewRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut status: ResMut<FileStatusRes>,
) -> Result {
    let ctx = contexts.ctx_mut()?;

    if paste.open {
        let mut open = true;
        let title = if paste.as_project { "Abrir proyecto (pegar JSON)" } else { "Importar FOLD (pegar JSON)" };
        egui::Window::new(title).open(&mut open).default_width(420.0).show(ctx, |ui| {
            ui.label("Pega aquí el contenido del archivo:");
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut paste.text).desired_rows(8).desired_width(f32::INFINITY));
            });
            if let Some(e) = &paste.error {
                ui.colored_label(egui::Color32::from_rgb(230, 90, 80), e);
            }
            if ui.button("Cargar").clicked() {
                match parse_incoming(&paste.text, paste.as_project, document.0.grid_divisions()) {
                    Ok((doc, prefs)) => {
                        adopt_document(doc, prefs, &mut document, &mut history, &mut selection, &mut view, &mut feedback);
                        status.0 = Some("documento cargado (tecla E para editarlo)".to_string());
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
                                adopt_document(file.document, file.view, &mut document, &mut history, &mut selection, &mut view, &mut feedback);
                                status.0 = Some("sesión recuperada (tecla E para editarla)".to_string());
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

/// Arranque: si hay autoguardado NO VACÍO, se ofrece recuperarlo (nunca se
/// restaura en silencio; un autosave del documento vacío no molesta).
pub fn check_recovery_on_startup(mut recovery: ResMut<RecoveryRes>) {
    if let Some(json) = platform::autosave_read() {
        let is_meaningful = formats::project::load_project(&json)
            .map(|f| !f.document.is_empty())
            .unwrap_or(false);
        if is_meaningful {
            recovery.0 = Some(json);
        }
    }
}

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
        view.0.map(|v| formats::project::ViewPrefs { center: v.center, half_extent: v.half_extent }),
    );
    platform::autosave_write(&json);
    autosave.last_saved = Some(document.0.clone());
}
