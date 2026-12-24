//! Lo que se adjunta: del diálogo, soltado sobre la ventana o del portapapeles. Se lee en otro
//! hilo.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};

use agent_chat::{Attachment, EXTENSIONS, MAX_FILES};

/// Más no lo admitiría el chat de todas formas.
const MAX_BYTES: u64 = 64 * 1024 * 1024;

type Read = Result<Attachment, String>;

pub struct Files {
    tx: mpsc::Sender<Read>,
    rx: Mutex<mpsc::Receiver<Read>>,
    /// Lecturas en marcha.
    pending: Arc<AtomicUsize>,
}

impl Default for Files {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Files { tx, rx: Mutex::new(rx), pending: Arc::default() }
    }
}

/// El diálogo del sistema. Vacío = se canceló.
pub fn pick() -> Vec<PathBuf> {
    rfd::FileDialog::new()
        .add_filter("imágenes, patrones y texto", &EXTENSIONS)
        .pick_files()
        .unwrap_or_default()
}

impl Files {
    /// ¿Falta algo por leer? Si no, [`Self::ready`] ya lo tiene todo.
    pub(super) fn busy(&self) -> bool {
        self.pending.load(Ordering::Acquire) > 0
    }

    pub(super) fn ready(&self) -> Vec<Read> {
        self.rx.lock().map(|rx| rx.try_iter().collect()).unwrap_or_default()
    }

    pub fn read(&self, paths: Vec<PathBuf>, wake: impl Fn() + Send + 'static) {
        self.work(wake, move |tx| {
            for path in paths {
                let _ = tx.send(open(&path));
            }
        });
    }

    /// Lo que ya se ha leído de lo soltado sobre la ventana.
    pub fn dropped(&self, files: Vec<(String, Result<Vec<u8>, String>)>) {
        self.work(
            || {},
            move |tx| {
                for (name, bytes) in files {
                    let _ = tx.send(named(&name, bytes));
                }
            },
        );
    }

    /// Una imagen o archivos copiados. Si no hay, no pasa nada.
    pub fn paste(&self, wake: impl Fn() + Send + 'static) {
        self.work(wake, |tx| {
            let Ok(mut clipboard) = arboard::Clipboard::new() else { return };
            if let Ok(paths) = clipboard.get().file_list() {
                for path in paths.iter().take(MAX_FILES) {
                    let _ = tx.send(open(path));
                }
                return;
            }
            let Ok(image) = clipboard.get_image() else { return };
            let bytes = png(image.width, image.height, &image.bytes);
            let _ = tx.send(named("Imagen pegada", bytes));
        });
    }

    fn work(
        &self,
        wake: impl Fn() + Send + 'static,
        job: impl FnOnce(&mpsc::Sender<Read>) + Send + 'static,
    ) {
        let (tx, pending) = (self.tx.clone(), self.pending.clone());
        pending.fetch_add(1, Ordering::Relaxed);
        std::thread::spawn(move || {
            job(&tx);
            pending.fetch_sub(1, Ordering::Release);
            wake();
        });
    }
}

fn open(path: &Path) -> Read {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    let bytes =
        std::fs::metadata(path).map_err(|e| format!("no se puede leer ({e})")).and_then(|meta| {
            match meta.len() {
                _ if meta.is_dir() => Err("es una carpeta".to_string()),
                size if size > MAX_BYTES => Err("es demasiado grande".to_string()),
                _ => std::fs::read(path).map_err(|e| format!("no se puede leer ({e})")),
            }
        });
    named(&name, bytes)
}

fn named(name: &str, bytes: Result<Vec<u8>, String>) -> Read {
    bytes.and_then(|bytes| Attachment::read(name, &bytes)).map_err(|why| format!("{name}: {why}."))
}

pub(super) fn png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let size = |n| u32::try_from(n).map_err(|_| "es demasiado grande".to_string());
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, size(width)?, size(height)?);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(rgba))
        .map_err(|e| format!("no se ha podido copiar ({e})"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA que lo pegado y lo leído del disco se puede mandar, y que lo que no, lo dice.
    #[test]
    fn se_leen_archivos_e_imagenes_pegadas() {
        assert!(named("Imagen pegada", png(2, 1, &[255; 8])).unwrap().is_image());
        assert!(png(2, 2, &[255; 8]).is_err());
        let dir = tempfile::tempdir().unwrap();
        let good = dir.path().join("a.cp");
        std::fs::write(&good, "1 0 0 1 1").unwrap();
        let files = Files::default();
        let (tx, rx) = mpsc::channel();
        files.read(vec![good, dir.path().into()], move || tx.send(()).unwrap());
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert!(!files.busy());
        let read = files.ready();
        assert_eq!(read[0].as_ref().unwrap().name, "a.cp");
        assert!(read[1].as_ref().unwrap_err().ends_with("es una carpeta."));
    }
}
