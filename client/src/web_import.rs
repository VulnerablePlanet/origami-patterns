//! «Importar…» desde la pantalla de proyectos, en el NAVEGADOR.
//!
//! En escritorio el selector de archivos (`rfd`) es bloqueante y devuelve los
//! archivos en el acto. En el navegador no existe nada así: el usuario elige en un
//! evento del DOM, que ocurre DESPUÉS de que la función que abrió el selector haya
//! terminado, y los bytes de cada archivo llegan de uno en uno por `FileReader`.
//! De ahí el canal: el selector deja el LOTE completo en [`ProjectsPickRes`] y
//! [`projects_import_poll`] se lo entrega a la pantalla de proyectos, que lo importa
//! como cualquier otro (`import_files`: un proyecto nuevo por archivo, un único aviso
//! al terminar).
//!
//! `projects_import_poll` compila en todas las plataformas para poder probarse en
//! nativo; el selector real (`web-sys`) solo existe en wasm32.

use bevy::prelude::*;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;

use crate::project_store::StoreClientRes;
use crate::projects_ui::{IncomingFile, ProjectsScreenRes};

/// Un archivo elegido: su nombre y sus bytes, o la causa de que no se pudiera leer.
pub type PickedFile = (String, Result<Vec<u8>, String>);

/// Todos los archivos de UNA selección, en el orden en que el usuario los eligió.
pub type PickedBatch = Vec<PickedFile>;

/// El canal por el que llegan los lotes elegidos en el navegador.
///
/// `Resource` exige `Send + Sync` y un `mpsc::Receiver` es `Send` pero no `Sync`:
/// de ahí el `Mutex` (mismo patrón que `FilePickRes`).
#[derive(Resource)]
pub struct ProjectsPickRes {
    pub sender: Sender<PickedBatch>,
    receiver: Mutex<Receiver<PickedBatch>>,
}

impl Default for ProjectsPickRes {
    fn default() -> Self {
        let (sender, receiver) = channel();
        ProjectsPickRes { sender, receiver: Mutex::new(receiver) }
    }
}

/// Entrega a la pantalla de proyectos los lotes que el selector ha ido dejando.
/// Sin almacén no recoge nada (los lotes esperan: no se pierden).
pub fn projects_import_poll(
    pick: Res<ProjectsPickRes>,
    mut state: ResMut<ProjectsScreenRes>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    let Some(mut client) = client else { return };
    let batches: Vec<PickedBatch> = match pick.receiver.lock() {
        Ok(rx) => rx.try_iter().collect(),
        Err(_) => return,
    };
    for batch in batches {
        let files: Vec<IncomingFile> =
            batch.into_iter().map(|(name, bytes)| IncomingFile { name, bytes }).collect();
        state.import_files(files, &mut client);
    }
}

/// «Importar…» pulsado en la lista: abre el selector del navegador.
#[cfg(target_arch = "wasm32")]
pub fn projects_import_dialog(mut state: ResMut<ProjectsScreenRes>, pick: Res<ProjectsPickRes>) {
    if !state.take_import_request() {
        return;
    }
    if let Err(why) = browser::request_pick_files(&pick.sender) {
        state.push_notice(
            crate::projects_ui::Level::Error,
            format!("No se pudo abrir el selector de archivos: {why}"),
            None,
        );
    }
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use super::{PickedBatch, PickedFile};
    use crate::project_store::web_logic::BatchCollector;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::mpsc::Sender;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;

    /// Las extensiones que acepta la importación (las mismas que en escritorio):
    /// el proyecto, los cinco formatos que se importan y los que `detect` sabe
    /// avisar como no soportados, para que la alerta se pueda ver.
    fn accept() -> String {
        std::iter::once("origami")
            .chain(crate::file_io::pattern_picker_exts())
            .map(|e| format!(".{e}"))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// Abre el `<input type=file multiple>` del navegador. Los archivos se leen de
    /// uno en uno con `FileReader`; cuando llega el último, el LOTE entero va al
    /// canal (así la importación avisa una sola vez).
    ///
    /// Los cierres se `forget`ean a propósito, como en `file_io::open_bytes`: el DOM
    /// los llamará cuando el usuario elija y soltarlos antes dejaría punteros muertos.
    /// El coste es un puñado de bytes por importación.
    pub fn request_pick_files(sender: &Sender<PickedBatch>) -> Result<(), String> {
        let document = web_sys::window()
            .and_then(|w| w.document())
            .ok_or_else(|| "sin documento en el navegador".to_string())?;
        let input = document
            .create_element("input")
            .map_err(|_| "no se pudo crear el selector".to_string())?
            .dyn_into::<web_sys::HtmlInputElement>()
            .map_err(|_| "el selector no es un input".to_string())?;
        input.set_type("file");
        input.set_multiple(true);
        input.set_accept(&accept());

        let entrada = input.clone();
        let canal = sender.clone();
        let al_elegir = Closure::<dyn FnMut()>::new(move || {
            let Some(archivos) = entrada.files() else { return };
            let total = archivos.length() as usize;
            if total == 0 {
                return;
            }
            let lote = Rc::new(RefCell::new(BatchCollector::<PickedFile>::new(total)));
            for indice in 0..total {
                let Some(archivo) = archivos.item(indice as u32) else {
                    entregar(&lote, &canal, indice, (String::new(), Err("archivo ausente".into())));
                    continue;
                };
                leer(archivo, indice, lote.clone(), canal.clone());
            }
        });
        input.set_onchange(Some(al_elegir.as_ref().unchecked_ref()));
        al_elegir.forget();
        input.click();
        Ok(())
    }

    fn entregar(
        lote: &Rc<RefCell<BatchCollector<PickedFile>>>,
        canal: &Sender<PickedBatch>,
        indice: usize,
        archivo: PickedFile,
    ) {
        let completo = lote.borrow_mut().put(indice, archivo);
        if let Some(batch) = completo {
            let _ = canal.send(batch);
        }
    }

    fn leer(
        archivo: web_sys::File,
        indice: usize,
        lote: Rc<RefCell<BatchCollector<PickedFile>>>,
        canal: Sender<PickedBatch>,
    ) {
        let nombre = archivo.name();
        let Ok(lector) = web_sys::FileReader::new() else {
            entregar(&lote, &canal, indice, (nombre, Err("el navegador no da FileReader".into())));
            return;
        };
        let leido = lector.clone();
        let (lote_ok, canal_ok, nombre_ok) = (lote.clone(), canal.clone(), nombre.clone());
        let al_cargar = Closure::<dyn FnMut()>::new(move || {
            let resultado = match leido.result() {
                Ok(buffer) => Ok(js_sys::Uint8Array::new(&buffer).to_vec()),
                Err(_) => Err("lectura fallida".to_string()),
            };
            entregar(&lote_ok, &canal_ok, indice, (nombre_ok.clone(), resultado));
        });
        lector.set_onload(Some(al_cargar.as_ref().unchecked_ref()));
        al_cargar.forget();
        let (lote_err, canal_err, nombre_err) = (lote.clone(), canal.clone(), nombre.clone());
        let al_fallar = Closure::<dyn FnMut()>::new(move || {
            entregar(
                &lote_err,
                &canal_err,
                indice,
                (nombre_err.clone(), Err("no se pudo leer el archivo".to_string())),
            );
        });
        lector.set_onerror(Some(al_fallar.as_ref().unchecked_ref()));
        al_fallar.forget();
        if lector.read_as_array_buffer(&archivo).is_err() {
            entregar(&lote, &canal, indice, (nombre, Err("no se pudo leer el archivo".into())));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    const FOLD: &str = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0],[0,2]],"edges_assignment":["B","B","B","B","V"]}"#;

    fn world_with_client() -> World {
        let mut world = World::new();
        world.init_resource::<ProjectsPickRes>();
        world.init_resource::<ProjectsScreenRes>();
        world.insert_non_send_resource(StoreClientRes::inline());
        world
    }

    fn send(world: &World, batch: PickedBatch) {
        world.resource::<ProjectsPickRes>().sender.send(batch).unwrap();
    }

    fn fold(name: &str) -> PickedFile {
        (name.to_string(), Ok(FOLD.as_bytes().to_vec()))
    }

    #[test]
    fn un_lote_elegido_en_el_navegador_llega_a_la_importacion() {
        let mut world = world_with_client();
        send(&world, vec![fold("a.fold"), fold("b.fold")]);
        world.run_system_once(projects_import_poll).unwrap();
        // Cada archivo ya está en marcha en el almacén (una petición por archivo).
        let state = world.resource::<ProjectsScreenRes>();
        assert_eq!(state.importing(), 2, "los dos archivos del lote se están importando");
    }

    #[test]
    fn varios_lotes_se_entregan_todos_en_orden() {
        let mut world = world_with_client();
        send(&world, vec![fold("a.fold")]);
        send(&world, vec![fold("b.fold"), fold("c.fold")]);
        world.run_system_once(projects_import_poll).unwrap();
        assert_eq!(world.resource::<ProjectsScreenRes>().importing(), 3);
    }

    #[test]
    fn un_archivo_ilegible_del_lote_no_impide_importar_el_resto() {
        let mut world = world_with_client();
        send(
            &world,
            vec![fold("a.fold"), ("roto.fold".to_string(), Err("lectura fallida".to_string()))],
        );
        world.run_system_once(projects_import_poll).unwrap();
        assert_eq!(world.resource::<ProjectsScreenRes>().importing(), 1);
    }

    #[test]
    fn sin_lotes_no_hace_nada() {
        let mut world = world_with_client();
        world.run_system_once(projects_import_poll).unwrap();
        assert_eq!(world.resource::<ProjectsScreenRes>().importing(), 0);
    }

    #[test]
    fn sin_almacen_los_lotes_esperan_sin_perderse() {
        let mut world = World::new();
        world.init_resource::<ProjectsPickRes>();
        world.init_resource::<ProjectsScreenRes>();
        send(&world, vec![fold("a.fold")]);
        world.run_system_once(projects_import_poll).unwrap();
        assert_eq!(world.resource::<ProjectsScreenRes>().importing(), 0);
        // Llega el almacén: ahora sí se entrega lo que esperaba.
        world.insert_non_send_resource(StoreClientRes::inline());
        world.run_system_once(projects_import_poll).unwrap();
        assert_eq!(world.resource::<ProjectsScreenRes>().importing(), 1);
    }
}
