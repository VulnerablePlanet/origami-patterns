//! Arrastrar y soltar archivos para importar (PM-IMP-1). Solo escritorio: en la web
//! la pantalla de proyectos no existe todavía.
//!
//! Soltar uno o varios archivos sobre la ventana hace lo mismo que «Importar…» de
//! la lista (`ProjectsScreenRes::import_files`): cada archivo válido crea un
//! proyecto NUEVO destacado, sin abrirlo, y un único aviso cuenta los fallidos.
//!
//! DECISIÓN para el EDITOR (con un proyecto abierto): soltar un archivo lo importa
//! como proyecto NUEVO, igual que en la lista, y NO toca el documento abierto. La
//! alternativa (sustituir el documento actual) pierde trabajo con un gesto tan
//! fácil de hacer sin querer como soltar un archivo; quien quiera traer un patrón
//! AL documento abierto sigue teniendo Archivo > «Importar patrón…». El resultado
//! se dice en la barra de estado del editor.
//!
//! Con el CHAT abierto en el editor, lo soltado se adjunta al mensaje: es lo que se espera de un
//! chat, y el sistema no dice sobre qué parte de la ventana se suelta. La indicación lo avisa.
//!
//! Los bytes se leen en un hilo aparte y llegan por un canal; la DECODIFICACIÓN
//! (PNG, PDF, SVG…) también va en otro hilo, dentro de `ProjectsScreenRes::import_files`,
//! con un tope de archivos por lote: un PDF grande no congela el fotograma. El sistema
//! que entrega los archivos los recoge cuando están. La lógica (traducir eventos, leer,
//! entregar) es pura y se prueba sin ventana; el pintado de la indicación es un humo
//! headless.

use std::path::PathBuf;
use std::sync::{mpsc, Mutex};

use bevy::prelude::*;
use bevy::window::FileDragAndDrop;
use bevy_egui::egui;

use crate::app_screen::{AppScreen, AppScreenRes};
use crate::chat::ChatRes;
use crate::file_io::FileStatusRes;
use crate::project_store::StoreClientRes;
use crate::projects_ui::{IncomingFile, ProjectsScreenRes};
use crate::ui::ChatStatusRes;

/// Lo más grande que se lee de un archivo soltado. Más que cualquier patrón real;
/// es un tope para no tragarse la memoria si se suelta un vídeo por error.
pub const MAX_DROPPED_BYTES: u64 = 64 * 1024 * 1024;

/// Lo que le importa a esta función de un evento de arrastre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropEvent {
    /// Hay un archivo encima de la ventana.
    Hover,
    /// El archivo se retiró sin soltarlo.
    Cancel,
    /// Se soltó este archivo.
    Dropped(PathBuf),
}

impl DropEvent {
    pub fn from_bevy(event: &FileDragAndDrop) -> DropEvent {
        match event {
            FileDragAndDrop::HoveredFile { .. } => DropEvent::Hover,
            FileDragAndDrop::HoveredFileCanceled { .. } => DropEvent::Cancel,
            FileDragAndDrop::DroppedFile { path_buf, .. } => DropEvent::Dropped(path_buf.clone()),
        }
    }
}

/// De dónde viene un lote de archivos leídos. Viaja CON el lote por el canal: emparejar
/// «lo esperado» con «lo recibido» por tamaño fallaba cuando dos lotes caían en el mismo
/// fotograma (el arranque y un arrastre) y dejaba una expectativa colgada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchOrigin {
    /// Archivos soltados sobre la ventana: NUNCA se abren solos.
    Drop,
    /// Archivos de los argumentos de arranque; `open_after` pide abrir el proyecto
    /// resultante al terminar la importación (D5: lote de UN archivo).
    Launch { open_after: bool },
}

impl BatchOrigin {
    /// ¿Hay que abrir el proyecto resultante al terminar de importar el lote?
    pub fn open_after(self) -> bool {
        matches!(self, BatchOrigin::Launch { open_after: true })
    }
}

/// Un lote de archivos ya leídos, con su origen.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadBatch {
    pub origin: BatchOrigin,
    pub files: Vec<IncomingFile>,
}

/// El estado del arrastre y el canal por el que llegan los lotes ya leídos.
#[derive(Resource)]
pub struct DropRes {
    hovering: bool,
    tx: mpsc::Sender<ReadBatch>,
    rx: Mutex<mpsc::Receiver<ReadBatch>>,
}

impl Default for DropRes {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        DropRes { hovering: false, tx, rx: Mutex::new(rx) }
    }
}

impl DropRes {
    /// ¿Hay un archivo encima de la ventana ahora mismo?
    pub fn hovering(&self) -> bool {
        self.hovering
    }

    /// Aplica los eventos del fotograma y devuelve los archivos soltados, en orden.
    pub fn apply(&mut self, events: impl IntoIterator<Item = DropEvent>) -> Vec<PathBuf> {
        let mut dropped = Vec::new();
        for event in events {
            match event {
                DropEvent::Hover => self.hovering = true,
                DropEvent::Cancel => self.hovering = false,
                DropEvent::Dropped(path) => {
                    self.hovering = false;
                    dropped.push(path);
                }
            }
        }
        dropped
    }

    /// Lee `paths` (archivos SOLTADOS) en un hilo y deja el lote en el canal.
    pub fn start_reading(&self, paths: Vec<PathBuf>) {
        self.read_in_thread(paths, BatchOrigin::Drop);
    }

    /// Lee `paths` (archivos de los argumentos de arranque) en un hilo; `open_after`
    /// pide abrir el proyecto resultante al terminar de importar.
    pub fn start_reading_launch(&self, paths: Vec<PathBuf>, open_after: bool) {
        self.read_in_thread(paths, BatchOrigin::Launch { open_after });
    }

    fn read_in_thread(&self, paths: Vec<PathBuf>, origin: BatchOrigin) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let files = read_dropped(paths, MAX_DROPPED_BYTES);
            // Si la aplicación ya cerró, nadie escucha: no es un error.
            let _ = tx.send(ReadBatch { origin, files });
        });
    }

    /// Los lotes que ya terminaron de leerse, SIN fusionar, en el orden en que acabó
    /// cada uno y con su origen.
    pub fn take_ready(&self) -> Vec<ReadBatch> {
        let Ok(rx) = self.rx.lock() else { return Vec::new() };
        rx.try_iter().collect()
    }
}

/// Lee los archivos soltados. Un archivo que no se puede leer (o es una carpeta, o
/// pasa de `max` bytes) NO aborta el resto: llega con su causa y el importador lo
/// cuenta en el aviso de fallidos.
pub fn read_dropped(paths: Vec<PathBuf>, max: u64) -> Vec<IncomingFile> {
    paths
        .into_iter()
        .map(|path| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let bytes = read_one(&path, max);
            IncomingFile { name, bytes }
        })
        .collect()
}

fn read_one(path: &std::path::Path, max: u64) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("no se pudo leer: {e}"))?;
    if meta.is_dir() {
        return Err("es una carpeta, no un archivo".to_string());
    }
    if meta.len() > max {
        return Err("el archivo es demasiado grande".to_string());
    }
    std::fs::read(path).map_err(|e| format!("no se pudo leer: {e}"))
}

/// Traduce los eventos de Bevy, lee lo soltado en un hilo y mantiene la indicación.
pub fn collect_dropped(mut events: MessageReader<FileDragAndDrop>, mut drop: ResMut<DropRes>) {
    let dropped = drop.apply(events.read().map(DropEvent::from_bevy));
    if !dropped.is_empty() {
        drop.start_reading(dropped);
    }
}

/// Entrega a la importación lo que ya se leyó. Corre en CUALQUIER pantalla: en la
/// lista y en el editor el camino es el mismo (ver la decisión del módulo).
pub fn deliver_dropped(
    drop: Res<DropRes>,
    mut state: ResMut<ProjectsScreenRes>,
    client: Option<NonSendMut<StoreClientRes>>,
    screen: Option<Res<AppScreenRes>>,
    chat_status: Option<Res<ChatStatusRes>>,
    mut chat: Option<ResMut<ChatRes>>,
) {
    // H9: el cliente se comprueba ANTES de drenar el canal. Con el orden contrario,
    // los archivos leidos antes de que el almacen exista (p. ej. los de los argumentos
    // de arranque) se sacaban de la cola y se tiraban en silencio.
    let Some(mut client) = client else { return };
    let to_chat = screen.is_some_and(|s| chat_takes(&s.screen(), chat_status.as_deref()));
    for batch in drop.take_ready() {
        if let Some(chat) = chat.as_mut().filter(|_| to_chat && batch.origin == BatchOrigin::Drop) {
            chat.attach_dropped(batch.files.into_iter().map(|f| (f.name, f.bytes)).collect());
            continue;
        }
        state.import_batch(batch.files, batch.origin.open_after(), &mut client);
    }
}

/// El resultado de una importación soltada desde el EDITOR va a su barra de estado
/// (la lista tiene sus propios avisos). Siempre se vacía: un resumen viejo no debe
/// salir más tarde en otra pantalla.
pub fn report_to_editor(
    screen: Res<AppScreenRes>,
    mut state: ResMut<ProjectsScreenRes>,
    mut status: ResMut<FileStatusRes>,
) {
    let Some(report) = state.take_import_report() else { return };
    if matches!(screen.screen(), AppScreen::Editor(_)) {
        status.0 = Some(report);
    }
}

/// ¿Va al chat lo que se suelte ahora?
fn chat_takes(screen: &AppScreen, chat: Option<&ChatStatusRes>) -> bool {
    matches!(screen, AppScreen::Editor(_)) && chat.is_some_and(|c| c.open)
}

/// El texto de la indicación mientras se arrastra encima, según la pantalla.
pub fn hint_text(screen: &AppScreen, chat: Option<&ChatStatusRes>) -> &'static str {
    match screen {
        _ if chat_takes(screen, chat) => "Suelta para adjuntar al chat",
        AppScreen::Projects => "Suelta para importar a tus proyectos",
        AppScreen::Editor(_) => "Suelta para importar como proyecto nuevo",
    }
}

/// Pinta la indicación «suelta aquí» sobre toda la ventana.
pub fn paint_hint(ctx: &egui::Context, text: &str) {
    let painter =
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop_hint")));
    let rect = ctx.content_rect();
    painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(150));
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(26.0),
        egui::Color32::WHITE,
    );
}

/// Sistema: la indicación mientras hay un archivo encima.
pub fn drop_hint_ui(
    mut contexts: bevy_egui::EguiContexts,
    drop: Res<DropRes>,
    screen: Res<AppScreenRes>,
    chat: Option<Res<ChatStatusRes>>,
) -> Result {
    if drop.hovering() {
        paint_hint(contexts.ctx_mut()?, hint_text(&screen.screen(), chat.as_deref()));
    }
    Ok(())
}

pub struct FileDropPlugin;

impl Plugin for FileDropPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<FileDragAndDrop>()
            .init_resource::<DropRes>()
            .add_systems(Update, (collect_dropped, deliver_dropped, report_to_editor).chain())
            .add_systems(bevy_egui::EguiPrimaryContextPass, drop_hint_ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn dir_temporal() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn lee_cada_archivo_con_su_nombre_y_sus_bytes_en_orden() {
        let dir = dir_temporal();
        let a = dir.path().join("cuadrado.fold");
        let b = dir.path().join("otro.cp");
        std::fs::write(&a, b"{}").unwrap();
        std::fs::write(&b, b"1 0 0 1 1\n").unwrap();
        let leidos = read_dropped(vec![a, b], MAX_DROPPED_BYTES);
        assert_eq!(
            leidos,
            vec![
                IncomingFile { name: "cuadrado.fold".into(), bytes: Ok(b"{}".to_vec()) },
                IncomingFile { name: "otro.cp".into(), bytes: Ok(b"1 0 0 1 1\n".to_vec()) },
            ]
        );
    }

    #[test]
    fn un_archivo_ilegible_no_aborta_el_resto_y_lleva_su_causa() {
        let dir = dir_temporal();
        let bueno = dir.path().join("bueno.fold");
        std::fs::write(&bueno, b"{}").unwrap();
        let falta = dir.path().join("falta.fold");
        let carpeta = dir.path().join("una carpeta");
        std::fs::create_dir(&carpeta).unwrap();
        let leidos = read_dropped(vec![falta, carpeta, bueno], MAX_DROPPED_BYTES);
        assert_eq!(leidos.len(), 3);
        assert_eq!(leidos[0].name, "falta.fold");
        assert!(leidos[0].bytes.is_err());
        assert_eq!(leidos[1].name, "una carpeta");
        assert!(leidos[1].bytes.as_ref().unwrap_err().contains("carpeta"), "{:?}", leidos[1]);
        assert_eq!(leidos[2].bytes, Ok(b"{}".to_vec()));
    }

    #[test]
    fn un_archivo_mas_grande_que_el_tope_no_se_lee() {
        let dir = dir_temporal();
        let grande = dir.path().join("grande.pdf");
        std::fs::write(&grande, vec![0u8; 11]).unwrap();
        let justo = dir.path().join("justo.pdf");
        std::fs::write(&justo, vec![0u8; 10]).unwrap();
        let leidos = read_dropped(vec![grande, justo], 10);
        assert!(leidos[0].bytes.as_ref().unwrap_err().contains("grande"), "{:?}", leidos[0]);
        assert_eq!(leidos[1].bytes.as_ref().map(Vec::len), Ok(10), "justo en el tope SI se lee");
    }

    #[test]
    fn los_eventos_marcan_el_arrastre_y_devuelven_lo_soltado_en_orden() {
        let mut drop = DropRes::default();
        assert!(!drop.hovering());
        assert!(drop.apply([DropEvent::Hover]).is_empty());
        assert!(drop.hovering());
        assert!(drop.apply([DropEvent::Cancel]).is_empty());
        assert!(!drop.hovering());
        drop.apply([DropEvent::Hover]);
        let soltado =
            drop.apply([DropEvent::Dropped("a.fold".into()), DropEvent::Dropped("b.cp".into())]);
        assert_eq!(soltado, vec![PathBuf::from("a.fold"), PathBuf::from("b.cp")]);
        assert!(!drop.hovering(), "al soltar la indicacion se va");
    }

    #[test]
    fn los_bytes_leidos_llegan_por_el_canal_sin_bloquear() {
        let dir = dir_temporal();
        let a = dir.path().join("a.fold");
        std::fs::write(&a, b"{}").unwrap();
        let drop = DropRes::default();
        assert!(drop.take_ready().is_empty(), "nada todavia");
        drop.start_reading(vec![a]);
        let limite = Instant::now() + Duration::from_secs(10);
        let mut todo = Vec::new();
        while todo.is_empty() && Instant::now() < limite {
            todo.extend(drop.take_ready());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(todo.len(), 1);
        assert_eq!(todo[0].origin, BatchOrigin::Drop);
        assert_eq!(todo[0].files[0].name, "a.fold");
        assert!(drop.take_ready().is_empty(), "se entrega una sola vez");
    }

    #[test]
    fn la_indicacion_depende_de_la_pantalla() {
        use project_store::{IdSource, RandomIdsForTests};
        let id = Some(RandomIdsForTests::new(1).new_id());
        let open = ChatStatusRes { open: true, ..default() };
        assert!(hint_text(&AppScreen::Projects, Some(&open)).contains("importar"));
        assert!(hint_text(&AppScreen::Editor(id), Some(&open)).contains("chat"));
        let editor = hint_text(&AppScreen::Editor(id), Some(&ChatStatusRes::default()));
        assert!(editor.contains("proyecto nuevo"), "{editor}");
        assert_ne!(editor, hint_text(&AppScreen::Projects, None));
    }

    fn lote(origin: BatchOrigin, nombre: &str) -> ReadBatch {
        ReadBatch {
            origin,
            files: vec![IncomingFile { name: nombre.into(), bytes: Ok(b"{}".to_vec()) }],
        }
    }

    /// El origen viaja CON el lote: `take_ready` no fusiona lotes, conserva su orden y su
    /// origen (antes devolvía un solo `Vec` y el origen se perdía).
    #[test]
    fn take_ready_no_fusiona_lotes_y_conserva_origen_y_orden() {
        let drop = DropRes::default();
        let arranque = lote(BatchOrigin::Launch { open_after: true }, "a.fold");
        let arrastre = lote(BatchOrigin::Drop, "b.fold");
        let otro = lote(BatchOrigin::Launch { open_after: false }, "c.fold");
        for l in [&arranque, &arrastre, &otro] {
            drop.tx.send(l.clone()).unwrap();
        }
        assert_eq!(drop.take_ready(), vec![arranque, arrastre, otro]);
        assert!(drop.take_ready().is_empty());
    }

    /// `start_reading` marca el lote como arrastre y `start_reading_launch` como arranque.
    #[test]
    fn los_hilos_de_lectura_etiquetan_el_origen() {
        let dir = dir_temporal();
        let a = dir.path().join("a.fold");
        std::fs::write(&a, b"{}").unwrap();
        for (launch, esperado) in
            [(false, BatchOrigin::Drop), (true, BatchOrigin::Launch { open_after: true })]
        {
            let drop = DropRes::default();
            if launch {
                drop.start_reading_launch(vec![a.clone()], true);
            } else {
                drop.start_reading(vec![a.clone()]);
            }
            let limite = Instant::now() + Duration::from_secs(10);
            let mut lotes = Vec::new();
            while lotes.is_empty() && Instant::now() < limite {
                lotes.extend(drop.take_ready());
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(lotes.len(), 1);
            assert_eq!(lotes[0].origin, esperado);
        }
    }

    /// H9 (spec «orden de arranque»): sin cliente del almacén los archivos leídos NO se
    /// pierden; se quedan en el canal hasta que aparece.
    #[test]
    fn deliver_dropped_sin_cliente_conserva_los_archivos() {
        let mut app = App::new();
        app.init_resource::<DropRes>().init_resource::<ProjectsScreenRes>();
        app.add_systems(Update, deliver_dropped);
        let archivo = IncomingFile { name: "a.fold".into(), bytes: Ok(b"{}".to_vec()) };
        let lote = ReadBatch { origin: BatchOrigin::Drop, files: vec![archivo] };
        app.world().resource::<DropRes>().tx.send(lote.clone()).unwrap();

        app.update(); // sin StoreClientRes
        let aun_en_cola = app.world().resource::<DropRes>().take_ready();
        assert_eq!(aun_en_cola, vec![lote.clone()], "se perdio al entregar sin cliente");

        // Con cliente, el archivo SI se entrega a la importacion.
        app.world().resource::<DropRes>().tx.send(lote).unwrap();
        app.world_mut().insert_non_send_resource(StoreClientRes::inline());
        app.update();
        assert!(app.world().resource::<DropRes>().take_ready().is_empty());
        let estado = app.world().resource::<ProjectsScreenRes>();
        assert!(estado.importing() > 0 || !estado.notices().is_empty(), "no llego a importar");
    }

    fn textos(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        shapes.iter().for_each(|s| walk(&s.shape, &mut out));
        out
    }

    #[test]
    fn la_indicacion_se_pinta_con_su_texto() {
        let ctx = egui::Context::default();
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
        let full = ctx.run(input, |ctx| paint_hint(ctx, "Suelta para importar"));
        assert!(textos(&full.shapes).iter().any(|t| t == "Suelta para importar"));
    }
}
