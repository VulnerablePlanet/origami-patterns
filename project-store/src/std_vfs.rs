//! `StdVfs`: el adaptador de ESCRITORIO del puerto `Vfs`, sobre `std::fs`.
//!
//! Solo existe fuera de wasm32: en el navegador no hay `std::fs`. Cada ruta
//! del puerto (`VPath`, segmentos ya validados) se cuelga de una raíz real.

use crate::clock::UtcMillis;
use crate::error::VfsError;
use crate::vfs::{DirEntry, Vfs};
use crate::vpath::VPath;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Reemplazo del archivo temporal por el destino (inyectable en tests).
type RenameFn = Box<dyn Fn(&Path, &Path) -> io::Result<()>>;

/// Esperas (ms) antes de cada reintento del `rename` ante `PermissionDenied`
/// (antivirus o indexador que tienen el archivo un instante): 20, 40 y 80.
pub const RENAME_RETRY_DELAYS_MS: [u64; 3] = [20, 40, 80];

pub struct StdVfs {
    root: PathBuf,
    rename: RenameFn,
    retry_delays_ms: [u64; 3],
    tmp_counter: AtomicU64,
    /// Cuántas veces se pidió durabilidad (`sync_all` de archivo o de carpeta).
    syncs: AtomicU64,
}

/// Traduce un error de `std::io` al del puerto. «Disco lleno» y «cuota» son
/// `QuotaExceeded`; el resto, `Io` con la causa legible.
pub(crate) fn map_io(e: &io::Error) -> VfsError {
    match e.kind() {
        io::ErrorKind::NotFound => VfsError::NotFound,
        io::ErrorKind::PermissionDenied => VfsError::PermissionDenied,
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => VfsError::QuotaExceeded,
        _ => VfsError::Io(e.to_string()),
    }
}

impl StdVfs {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        StdVfs {
            root: root.into(),
            rename: Box::new(|from, to| std::fs::rename(from, to)),
            retry_delays_ms: RENAME_RETRY_DELAYS_MS,
            tmp_counter: AtomicU64::new(0),
            syncs: AtomicU64::new(0),
        }
    }

    /// SOLO PARA PRUEBAS: sustituye el `rename` (para simular un antivirus que
    /// lo bloquea) y las esperas entre reintentos (para no dormir de verdad).
    #[doc(hidden)]
    pub fn with_rename_for_tests(
        mut self,
        rename: impl Fn(&Path, &Path) -> io::Result<()> + 'static,
        retry_delays_ms: [u64; 3],
    ) -> Self {
        self.rename = Box::new(rename);
        self.retry_delays_ms = retry_delays_ms;
        self
    }

    /// La raíz real en disco.
    /// Cuántos `sync_all` ha pedido este adaptador (archivo o carpeta): lo que
    /// distingue `write_atomic` de `write_atomic_cache`, que no deja huella en disco.
    pub fn fsync_count(&self) -> u64 {
        self.syncs.load(Ordering::Relaxed)
    }

    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    fn real(&self, path: &VPath) -> PathBuf {
        let mut p = self.root.clone();
        for s in path.segments() {
            p.push(s.as_str());
        }
        p
    }

    /// `rename` con reintentos ante `PermissionDenied` (antivirus o indexador
    /// con el archivo agarrado un instante): espera 20/40/80 ms entre intentos.
    fn rename_with_retries(&self, tmp: &Path, dest: &Path) -> io::Result<()> {
        let mut result = (self.rename)(tmp, dest);
        for delay in self.retry_delays_ms {
            match &result {
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                    result = (self.rename)(tmp, dest);
                }
                _ => break,
            }
        }
        result
    }
}

/// Fsync de la carpeta tras el `rename`, para que el reemplazo sobreviva a un
/// corte de luz. SOLO Unix: en Windows abrir un directorio da «acceso denegado»
/// (error 5, medido) y el `rename` ya es duradero a efectos prácticos. Mejor
/// esfuerzo: un fallo aquí no invalida una escritura que ya se hizo.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

fn millis(t: std::time::SystemTime) -> UtcMillis {
    let ms = match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(e) => -(e.duration().as_millis() as i64),
    };
    UtcMillis(ms)
}

impl StdVfs {
    /// Temporal en la misma carpeta + escritura + `rename`. `durable` pide ademas
    /// `sync_all` del archivo y de la carpeta; sin el, el `rename` sigue siendo
    /// atomico (nunca queda a medias) pero un apagon puede dejar la version anterior.
    fn write_tmp_rename(&self, path: &VPath, bytes: &[u8], durable: bool) -> Result<(), VfsError> {
        use std::io::Write;
        let dest = self.real(path);
        let (Some(parent), Some(name)) = (dest.parent(), dest.file_name()) else {
            return Err(VfsError::Io("la raíz no es un archivo".to_string()));
        };
        if dest.is_dir() {
            return Err(VfsError::Io("es un directorio".to_string()));
        }
        // Temporal en la MISMA carpeta: el `rename` no cruza de volumen. El
        // nombre no necesita azar: `create_new` falla si existiera (se salta al
        // siguiente), y proceso + contador lo hacen único entre procesos.
        let mut created = None;
        for _ in 0..16 {
            let n = self.tmp_counter.fetch_add(1, Ordering::Relaxed);
            let mut tmp_name = name.to_os_string();
            tmp_name.push(format!(".{}-{n}.tmp", std::process::id()));
            let tmp = parent.join(tmp_name);
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
                Ok(f) => {
                    created = Some((tmp, f));
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(map_io(&e)),
            }
        }
        let Some((tmp, mut f)) = created else {
            return Err(VfsError::Io("no se pudo crear un archivo temporal libre".to_string()));
        };

        let written = f.write_all(bytes).and_then(|()| {
            if durable {
                self.syncs.fetch_add(1, Ordering::Relaxed);
                f.sync_all()
            } else {
                Ok(())
            }
        });
        drop(f);
        if let Err(e) = written {
            let _ = std::fs::remove_file(&tmp);
            return Err(map_io(&e));
        }
        match self.rename_with_retries(&tmp, &dest) {
            Ok(()) => {
                if durable {
                    self.syncs.fetch_add(1, Ordering::Relaxed);
                    sync_dir(parent);
                }
                Ok(())
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                Err(map_io(&e))
            }
        }
    }
}

impl Vfs for StdVfs {
    async fn read(&self, path: &VPath) -> Result<Option<Vec<u8>>, VfsError> {
        let real = self.real(path);
        if real.is_dir() {
            return Err(VfsError::Io("es un directorio".to_string()));
        }
        match std::fs::read(&real) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(map_io(&e)),
        }
    }

    async fn write_atomic(&self, path: &VPath, bytes: &[u8]) -> Result<(), VfsError> {
        self.write_tmp_rename(path, bytes, true)
    }

    async fn write_atomic_cache(&self, path: &VPath, bytes: &[u8]) -> Result<(), VfsError> {
        self.write_tmp_rename(path, bytes, false)
    }

    async fn list_dir(&self, dir: &VPath) -> Result<Vec<DirEntry>, VfsError> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(self.real(dir)).map_err(|e| map_io(&e))? {
            let Ok(entry) = entry else { continue };
            // Un nombre que no es UTF-8 no es nuestro: se omite, no hace `panic`.
            let Some(name) = entry.file_name().to_str().map(str::to_string) else { continue };
            let Ok(kind) = entry.file_type() else { continue };
            out.push(DirEntry { name, is_dir: kind.is_dir() });
        }
        out.sort();
        Ok(out)
    }

    async fn create_dir_all(&self, dir: &VPath) -> Result<(), VfsError> {
        std::fs::create_dir_all(self.real(dir)).map_err(|e| map_io(&e))
    }

    async fn remove_file(&self, path: &VPath) -> Result<(), VfsError> {
        let real = self.real(path);
        if real.is_dir() {
            return Err(VfsError::Io("es un directorio".to_string()));
        }
        std::fs::remove_file(real).map_err(|e| map_io(&e))
    }

    async fn remove_dir_all(&self, dir: &VPath) -> Result<(), VfsError> {
        // La raíz del almacén NO se borra jamás (un id raro no puede llevar aquí).
        if dir.is_root() {
            return Err(VfsError::PermissionDenied);
        }
        let real = self.real(dir);
        if real.is_file() {
            return Err(VfsError::Io("no es un directorio".to_string()));
        }
        std::fs::remove_dir_all(real).map_err(|e| map_io(&e))
    }

    async fn modified_ms(&self, path: &VPath) -> Result<Option<UtcMillis>, VfsError> {
        match std::fs::metadata(self.real(path)) {
            Ok(m) => Ok(Some(millis(m.modified().map_err(|e| map_io(&e))?))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(map_io(&e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_on::block_on;

    fn run<T>(f: impl std::future::Future<Output = T>) -> T {
        block_on(f).expect("StdVfs resuelve al instante")
    }

    fn p(parts: &[&str]) -> VPath {
        VPath::from_segments(parts).unwrap()
    }

    fn fresh() -> (tempfile::TempDir, StdVfs) {
        let dir = tempfile::tempdir().unwrap();
        let vfs = StdVfs::new(dir.path());
        (dir, vfs)
    }

    #[test]
    fn leer_lo_que_no_existe_es_none() {
        let (_d, v) = fresh();
        assert_eq!(run(v.read(&p(&["nada"]))), Ok(None));
        assert_eq!(run(v.read(&p(&["no", "existe", "x"]))), Ok(None));
        assert_eq!(run(v.modified_ms(&p(&["nada"]))), Ok(None));
    }

    #[test]
    fn lee_archivos_y_directorios_del_disco_real() {
        let (d, v) = fresh();
        std::fs::create_dir(d.path().join("sub")).unwrap();
        std::fs::write(d.path().join("sub").join("a.txt"), b"hola").unwrap();
        assert_eq!(run(v.read(&p(&["sub", "a.txt"]))), Ok(Some(b"hola".to_vec())));
        let mut entries = run(v.list_dir(&VPath::root())).unwrap();
        entries.sort();
        assert_eq!(entries, vec![DirEntry { name: "sub".into(), is_dir: true }]);
        let sub = run(v.list_dir(&p(&["sub"]))).unwrap();
        assert_eq!(sub, vec![DirEntry { name: "a.txt".into(), is_dir: false }]);
        assert_eq!(run(v.list_dir(&p(&["nada"]))), Err(VfsError::NotFound));
    }

    #[test]
    fn leer_un_directorio_es_error_no_none() {
        let (d, v) = fresh();
        std::fs::create_dir(d.path().join("sub")).unwrap();
        assert!(matches!(run(v.read(&p(&["sub"]))), Err(VfsError::Io(_))));
    }

    #[test]
    fn modified_ms_da_una_fecha_razonable_de_archivos_y_carpetas() {
        let (d, v) = fresh();
        std::fs::create_dir(d.path().join("sub")).unwrap();
        std::fs::write(d.path().join("a"), b"x").unwrap();
        let ahora =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
                as i64;
        for ruta in [p(&["a"]), p(&["sub"])] {
            let t = run(v.modified_ms(&ruta)).unwrap().expect("existe");
            assert!((t.0 - ahora).abs() < 60_000, "{t:?} vs {ahora}");
        }
    }

    #[test]
    fn create_dir_all_es_idempotente_y_crea_los_padres() {
        let (d, v) = fresh();
        run(v.create_dir_all(&p(&["a", "b", "c"]))).unwrap();
        run(v.create_dir_all(&p(&["a", "b", "c"]))).unwrap();
        assert!(d.path().join("a").join("b").join("c").is_dir());
        std::fs::write(d.path().join("f"), b"x").unwrap();
        assert!(run(v.create_dir_all(&p(&["f", "g"]))).is_err(), "bajo un archivo no se puede");
    }

    /// Un nombre que no es UTF-8 (o no se puede representar) no tumba el
    /// listado ni hace `panic`: se omite, como cualquier cosa que no sea nuestra.
    #[test]
    fn los_nombres_no_utf8_no_hacen_panic() {
        let (d, v) = fresh();
        std::fs::write(d.path().join("ok.txt"), b"x").unwrap();
        let raro = nombre_no_utf8();
        if std::fs::write(d.path().join(&raro), b"y").is_err() {
            return; // el sistema de archivos no admite ese nombre: nada que probar
        }
        let entries = run(v.list_dir(&VPath::root())).unwrap();
        assert_eq!(entries, vec![DirEntry { name: "ok.txt".into(), is_dir: false }]);
    }

    #[cfg(windows)]
    fn nombre_no_utf8() -> std::ffi::OsString {
        use std::os::windows::ffi::OsStringExt;
        // 0xD800 suelto: sustituto alto sin pareja, válido en NTFS e ilegal en UTF-8.
        std::ffi::OsString::from_wide(&[b'a' as u16, 0xD800, b'b' as u16])
    }

    #[cfg(unix)]
    fn nombre_no_utf8() -> std::ffi::OsString {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(vec![b'a', 0xFF, b'b'])
    }
}

/// T6.2 — escritura atómica (PS-ATOM-1).
#[cfg(test)]
mod atomic_tests {
    use super::*;
    use crate::block_on::block_on;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    fn run<T>(f: impl std::future::Future<Output = T>) -> T {
        block_on(f).expect("StdVfs resuelve al instante")
    }

    fn p(parts: &[&str]) -> VPath {
        VPath::from_segments(parts).unwrap()
    }

    fn nombres(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn escribe_y_reemplaza_sin_dejar_temporales() {
        let d = tempfile::tempdir().unwrap();
        let v = StdVfs::new(d.path());
        run(v.write_atomic(&p(&["a.txt"]), b"uno")).unwrap();
        assert_eq!(run(v.read(&p(&["a.txt"]))), Ok(Some(b"uno".to_vec())));
        run(v.write_atomic(&p(&["a.txt"]), b"dos distinto")).unwrap();
        assert_eq!(run(v.read(&p(&["a.txt"]))), Ok(Some(b"dos distinto".to_vec())));
        assert_eq!(nombres(d.path()), vec!["a.txt"], "ningún .tmp queda");
    }

    /// `write_atomic` pide durabilidad (fsync del archivo); `write_atomic_cache`
    /// NO: es la vía de las cachés reconstruibles (decisión A, gate T10.1).
    #[test]
    fn write_atomic_cache_no_pide_fsync_y_write_atomic_si() {
        let d = tempfile::tempdir().unwrap();
        let v = StdVfs::new(d.path());
        run(v.write_atomic(&p(&["a.txt"]), b"uno")).unwrap();
        let tras_durable = v.fsync_count();
        assert!(tras_durable >= 1, "write_atomic hace fsync");
        run(v.write_atomic_cache(&p(&["a.txt"]), b"dos")).unwrap();
        run(v.write_atomic_cache(&p(&["b.txt"]), b"nuevo")).unwrap();
        assert_eq!(v.fsync_count(), tras_durable, "la caché no pide durabilidad");
    }

    /// Sin fsync NO se pierde la atomicidad: reemplaza, no deja `.tmp` y, si el
    /// `rename` falla, el destino sigue íntegro y el temporal se borra.
    #[test]
    fn write_atomic_cache_conserva_el_rename_atomico() {
        let d = tempfile::tempdir().unwrap();
        let v = StdVfs::new(d.path());
        run(v.write_atomic_cache(&p(&["m.json"]), b"uno")).unwrap();
        run(v.write_atomic_cache(&p(&["m.json"]), b"dos distinto")).unwrap();
        assert_eq!(run(v.read(&p(&["m.json"]))), Ok(Some(b"dos distinto".to_vec())));
        assert_eq!(nombres(d.path()), vec!["m.json"], "ningún .tmp queda");

        let roto = StdVfs::new(d.path())
            .with_rename_for_tests(|_, _| Err(io::Error::other("disco raro")), [0, 0, 0]);
        assert!(run(roto.write_atomic_cache(&p(&["m.json"]), b"NUEVO")).is_err());
        assert_eq!(run(v.read(&p(&["m.json"]))), Ok(Some(b"dos distinto".to_vec())));
        assert_eq!(nombres(d.path()), vec!["m.json"], "el .tmp se borró");
    }

    /// El temporal vive en la MISMA carpeta (si no, `rename` no sería atómico),
    /// termina en `.tmp` (el barrido lo reconoce) y su nombre no se repite.
    #[test]
    fn el_temporal_esta_en_la_misma_carpeta_y_es_unico() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("sub")).unwrap();
        let vistos: Rc<RefCell<Vec<(PathBuf, PathBuf)>>> = Rc::default();
        let log = vistos.clone();
        let v = StdVfs::new(d.path()).with_rename_for_tests(
            move |from, to| {
                log.borrow_mut().push((from.to_path_buf(), to.to_path_buf()));
                std::fs::rename(from, to)
            },
            [0, 0, 0],
        );
        run(v.write_atomic(&p(&["sub", "a.txt"]), b"1")).unwrap();
        run(v.write_atomic(&p(&["sub", "a.txt"]), b"2")).unwrap();
        let vistos = vistos.borrow();
        assert_eq!(vistos.len(), 2);
        for (tmp, dest) in vistos.iter() {
            assert_eq!(tmp.parent(), dest.parent());
            assert_eq!(dest.file_name().unwrap(), "a.txt");
            assert!(tmp.file_name().unwrap().to_str().unwrap().ends_with(".tmp"));
        }
        assert_ne!(vistos[0].0, vistos[1].0, "cada escritura, un temporal distinto");
    }

    /// El corte de verdad (proceso muerto antes del `rename`) deja un `.tmp`
    /// truncado y el destino INTACTO: lo anterior sigue leyéndose entero.
    #[test]
    fn con_un_tmp_truncado_sin_renombrar_el_contenido_previo_esta_integro() {
        let d = tempfile::tempdir().unwrap();
        let v = StdVfs::new(d.path());
        run(v.write_atomic(&p(&["a.txt"]), b"version buena")).unwrap();
        std::fs::write(d.path().join("a.txt.99-0.tmp"), b"vers").unwrap();
        assert_eq!(run(v.read(&p(&["a.txt"]))), Ok(Some(b"version buena".to_vec())));
    }

    /// Un `rename` que falla (no por permisos) deja el destino intacto y el
    /// temporal BORRADO.
    #[test]
    fn si_el_rename_falla_el_destino_sigue_integro_y_el_tmp_se_borra() {
        let d = tempfile::tempdir().unwrap();
        let v0 = StdVfs::new(d.path());
        run(v0.write_atomic(&p(&["a.txt"]), b"antes")).unwrap();
        let v = StdVfs::new(d.path())
            .with_rename_for_tests(|_, _| Err(io::Error::other("disco raro")), [0, 0, 0]);
        let r = run(v.write_atomic(&p(&["a.txt"]), b"despues"));
        assert!(matches!(r, Err(VfsError::Io(_))), "{r:?}");
        assert_eq!(run(v.read(&p(&["a.txt"]))), Ok(Some(b"antes".to_vec())));
        assert_eq!(nombres(d.path()), vec!["a.txt"]);
    }

    /// Medido en Windows 11: el reemplazo funciona aunque el destino esté
    /// abierto en lectura (otro proceso mirando el archivo).
    #[test]
    fn reemplaza_con_el_destino_abierto_en_lectura() {
        let d = tempfile::tempdir().unwrap();
        let v = StdVfs::new(d.path());
        run(v.write_atomic(&p(&["a.txt"]), b"uno")).unwrap();
        let abierto = std::fs::File::open(d.path().join("a.txt")).unwrap();
        run(v.write_atomic(&p(&["a.txt"]), b"dos")).unwrap();
        drop(abierto);
        assert_eq!(run(v.read(&p(&["a.txt"]))), Ok(Some(b"dos".to_vec())));
    }

    /// Antivirus/indexador: `PermissionDenied` se reintenta hasta 3 veces (4
    /// intentos en total) y, si cede, la escritura sale bien.
    #[test]
    fn reintenta_el_rename_ante_permission_denied_y_acaba_bien() {
        for fallos in 0..=3usize {
            let d = tempfile::tempdir().unwrap();
            let intentos = Rc::new(Cell::new(0usize));
            let n = intentos.clone();
            let v = StdVfs::new(d.path()).with_rename_for_tests(
                move |from, to| {
                    n.set(n.get() + 1);
                    if n.get() <= fallos {
                        Err(io::Error::from(io::ErrorKind::PermissionDenied))
                    } else {
                        std::fs::rename(from, to)
                    }
                },
                [0, 0, 0],
            );
            run(v.write_atomic(&p(&["a.txt"]), b"x")).unwrap_or_else(|e| panic!("{fallos}: {e}"));
            assert_eq!(intentos.get(), fallos + 1);
            assert_eq!(nombres(d.path()), vec!["a.txt"]);
        }
    }

    #[test]
    fn agotados_los_reintentos_da_error_y_borra_el_tmp() {
        let d = tempfile::tempdir().unwrap();
        let v0 = StdVfs::new(d.path());
        run(v0.write_atomic(&p(&["a.txt"]), b"antes")).unwrap();
        let intentos = Rc::new(Cell::new(0usize));
        let n = intentos.clone();
        let v = StdVfs::new(d.path()).with_rename_for_tests(
            move |_, _| {
                n.set(n.get() + 1);
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            },
            [0, 0, 0],
        );
        let r = run(v.write_atomic(&p(&["a.txt"]), b"despues"));
        assert_eq!(r, Err(VfsError::PermissionDenied));
        assert_eq!(intentos.get(), 4, "1 intento + 3 reintentos");
        assert_eq!(run(v.read(&p(&["a.txt"]))), Ok(Some(b"antes".to_vec())));
        assert_eq!(nombres(d.path()), vec!["a.txt"], "el .tmp se borró");
    }

    /// Lo que no es `PermissionDenied` no se reintenta (no ayuda esperar).
    #[test]
    fn otros_errores_no_se_reintentan() {
        let d = tempfile::tempdir().unwrap();
        let intentos = Rc::new(Cell::new(0usize));
        let n = intentos.clone();
        let v = StdVfs::new(d.path()).with_rename_for_tests(
            move |_, _| {
                n.set(n.get() + 1);
                Err(io::Error::other("x"))
            },
            [0, 0, 0],
        );
        assert!(run(v.write_atomic(&p(&["a.txt"]), b"x")).is_err());
        assert_eq!(intentos.get(), 1);
    }

    #[test]
    fn los_reintentos_esperan_20_40_80_ms_por_defecto() {
        assert_eq!(RENAME_RETRY_DELAYS_MS, [20, 40, 80]);
        let d = tempfile::tempdir().unwrap();
        assert_eq!(StdVfs::new(d.path()).retry_delays_ms, [20, 40, 80]);
    }

    #[test]
    fn sin_carpeta_padre_es_not_found_y_no_crea_nada() {
        let d = tempfile::tempdir().unwrap();
        let v = StdVfs::new(d.path());
        assert_eq!(run(v.write_atomic(&p(&["no", "a.txt"]), b"x")), Err(VfsError::NotFound));
        assert!(nombres(d.path()).is_empty());
    }

    #[test]
    fn escribir_sobre_un_directorio_es_error() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("sub")).unwrap();
        let v = StdVfs::new(d.path());
        assert!(matches!(run(v.write_atomic(&p(&["sub"]), b"x")), Err(VfsError::Io(_))));
        assert_eq!(nombres(d.path()), vec!["sub"]);
    }

    /// Un `.tmp` ajeno con el mismo nombre (resto de otro proceso con el mismo
    /// pid) ni se pisa ni impide escribir: se salta al siguiente nombre libre.
    #[test]
    fn un_tmp_preexistente_no_se_pisa_ni_bloquea_la_escritura() {
        let d = tempfile::tempdir().unwrap();
        let v = StdVfs::new(d.path());
        let ajeno = d.path().join(format!("a.txt.{}-0.tmp", std::process::id()));
        std::fs::write(&ajeno, b"ajeno").unwrap();
        run(v.write_atomic(&p(&["a.txt"]), b"mio")).unwrap();
        assert_eq!(std::fs::read(&ajeno).unwrap(), b"ajeno");
        assert_eq!(run(v.read(&p(&["a.txt"]))), Ok(Some(b"mio".to_vec())));
    }

    /// Disco lleno y cuota se traducen a `QuotaExceeded` (donde el SO lo dice).
    #[test]
    fn disco_lleno_es_quota_exceeded() {
        assert_eq!(map_io(&io::Error::from(io::ErrorKind::StorageFull)), VfsError::QuotaExceeded);
        assert_eq!(map_io(&io::Error::from(io::ErrorKind::QuotaExceeded)), VfsError::QuotaExceeded);
        assert_eq!(map_io(&io::Error::from(io::ErrorKind::NotFound)), VfsError::NotFound);
        assert!(matches!(map_io(&io::Error::other("x")), VfsError::Io(_)));
    }
}

/// T6.3 — borrados.
#[cfg(test)]
mod remove_tests {
    use super::*;
    use crate::block_on::block_on;

    fn run<T>(f: impl std::future::Future<Output = T>) -> T {
        block_on(f).expect("StdVfs resuelve al instante")
    }

    fn p(parts: &[&str]) -> VPath {
        VPath::from_segments(parts).unwrap()
    }

    #[test]
    fn remove_file_borra_y_distingue_lo_inexistente() {
        let d = tempfile::tempdir().unwrap();
        let v = StdVfs::new(d.path());
        std::fs::write(d.path().join("a.txt"), b"x").unwrap();
        run(v.remove_file(&p(&["a.txt"]))).unwrap();
        assert!(!d.path().join("a.txt").exists());
        assert_eq!(run(v.remove_file(&p(&["a.txt"]))), Err(VfsError::NotFound));
    }

    #[test]
    fn remove_file_no_borra_directorios() {
        let d = tempfile::tempdir().unwrap();
        let v = StdVfs::new(d.path());
        std::fs::create_dir(d.path().join("sub")).unwrap();
        assert!(run(v.remove_file(&p(&["sub"]))).is_err());
        assert!(d.path().join("sub").is_dir());
    }

    #[test]
    fn remove_dir_all_borra_el_arbol_entero() {
        let d = tempfile::tempdir().unwrap();
        let v = StdVfs::new(d.path());
        std::fs::create_dir_all(d.path().join("a").join("b")).unwrap();
        std::fs::write(d.path().join("a").join("b").join("f"), b"x").unwrap();
        std::fs::write(d.path().join("otro"), b"y").unwrap();
        run(v.remove_dir_all(&p(&["a"]))).unwrap();
        assert!(!d.path().join("a").exists());
        assert!(d.path().join("otro").exists(), "lo de al lado no se toca");
        assert_eq!(run(v.remove_dir_all(&p(&["a"]))), Err(VfsError::NotFound));
    }

    /// La raíz del almacén no se borra jamás: ni por error ni por un id raro.
    #[test]
    fn remove_dir_all_se_niega_a_borrar_la_raiz() {
        let d = tempfile::tempdir().unwrap();
        let v = StdVfs::new(d.path());
        std::fs::write(d.path().join("a.txt"), b"x").unwrap();
        assert_eq!(run(v.remove_dir_all(&VPath::root())), Err(VfsError::PermissionDenied));
        assert!(d.path().join("a.txt").exists());
    }

    #[test]
    fn remove_dir_all_sobre_un_archivo_es_error_y_no_lo_borra() {
        let d = tempfile::tempdir().unwrap();
        let v = StdVfs::new(d.path());
        std::fs::write(d.path().join("a.txt"), b"x").unwrap();
        assert!(run(v.remove_dir_all(&p(&["a.txt"]))).is_err());
        assert!(d.path().join("a.txt").exists());
    }
}
