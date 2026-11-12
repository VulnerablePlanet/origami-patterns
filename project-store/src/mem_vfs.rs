//! `MemVfs`: el sistema de archivos EN MEMORIA, con INYECCIÓN DE FALLOS.
//!
//! `MemoryStore = DirStore<MemVfs>`: prueba el layout real (carpetas, nombres,
//! orden de escritura) sin tocar el disco ni depender de la plataforma. La
//! inyección de fallos es lo que permite probar la atomicidad: «el disco se
//! llena a mitad de escribir», «se corta la luz antes del rename», «el
//! antivirus bloquea», y comprobar que el contenido anterior sigue íntegro.
//!
//! Modelo de una escritura interrumpida (como en disco real): `write_atomic`
//! escribe a un `<archivo>.crash.tmp` y SOLO al final lo promociona. Un corte
//! deja ese `.tmp` huérfano (truncado o completo) y el archivo destino intacto;
//! `DirStore` barre los `*.tmp` huérfanos.

use crate::clock::UtcMillis;
use crate::error::VfsError;
use crate::vfs::{DirEntry, Vfs};
use crate::vpath::VPath;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// Operación sobre la que se inyecta el fallo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Read,
    Write,
    Remove,
    ListDir,
}

/// Qué falla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Disco lleno / cuota.
    Quota,
    Io(String),
    Permission,
    /// Solo `Op::Write`: el corte llega tras `after_bytes`; queda un `.tmp`
    /// truncado y el destino intacto.
    TruncatedWrite {
        after_bytes: usize,
    },
    /// Solo `Op::Write`: el `.tmp` se escribió entero pero el `rename` nunca ocurre.
    BeforeRename,
}

#[derive(Debug, Clone)]
struct Rule {
    op: Op,
    suffix: String,
    fault: Fault,
    /// `None` = siempre; `Some(n)` = las próximas `n` veces.
    remaining: Option<usize>,
}

#[derive(Debug, Clone)]
struct FileEntry {
    bytes: Vec<u8>,
    modified: i64,
}

#[derive(Debug, Default)]
struct State {
    files: BTreeMap<String, FileEntry>,
    /// Directorio → fecha de modificación. La raíz (`""`) existe siempre.
    dirs: BTreeMap<String, i64>,
    rules: Vec<Rule>,
    reads: BTreeMap<String, usize>,
    writes: BTreeMap<String, usize>,
    /// Cuántas de las escrituras se pidieron SIN durabilidad (`write_atomic_cache`).
    cache_writes: usize,
    now: i64,
}

#[derive(Debug, Default)]
pub struct MemVfs {
    state: RefCell<State>,
}

impl MemVfs {
    pub fn new() -> Self {
        let vfs = MemVfs::default();
        vfs.state.borrow_mut().dirs.insert(String::new(), 0);
        vfs
    }

    /// Fecha con la que se sellan las próximas escrituras (el «reloj del disco»).
    pub fn set_now(&self, ms: i64) {
        self.state.borrow_mut().now = ms;
    }

    /// Inyecta un fallo: toda operación `op` sobre una ruta que TERMINE en
    /// `suffix` (p. ej. `"meta.json"`) falla `times` veces (`None` = siempre).
    pub fn inject(&self, op: Op, suffix: &str, fault: Fault, times: Option<usize>) {
        self.state.borrow_mut().rules.push(Rule {
            op,
            suffix: suffix.to_string(),
            fault,
            remaining: times,
        });
    }

    pub fn clear_faults(&self) {
        self.state.borrow_mut().rules.clear();
    }

    /// Cuántas lecturas se han hecho sobre rutas que terminan en `suffix`.
    pub fn read_count(&self, suffix: &str) -> usize {
        self.state.borrow().reads.iter().filter(|(k, _)| k.ends_with(suffix)).map(|(_, n)| n).sum()
    }

    pub fn reset_read_counts(&self) {
        self.state.borrow_mut().reads.clear();
    }

    /// Cuántas escrituras (`write_atomic` o `write_atomic_cache`) se han pedido
    /// sobre rutas que terminan en `suffix`, con o sin éxito. `put` no cuenta.
    pub fn write_count(&self, suffix: &str) -> usize {
        self.state.borrow().writes.iter().filter(|(k, _)| k.ends_with(suffix)).map(|(_, n)| n).sum()
    }

    /// Escrituras pedidas en total (cualquier ruta).
    pub fn total_writes(&self) -> usize {
        self.state.borrow().writes.values().sum()
    }

    /// Cuántas escrituras se pidieron sin durabilidad (`write_atomic_cache`).
    pub fn cache_write_count(&self) -> usize {
        self.state.borrow().cache_writes
    }

    pub fn reset_write_counts(&self) {
        let mut st = self.state.borrow_mut();
        st.writes.clear();
        st.cache_writes = 0;
    }

    /// Planta un archivo tal cual (creando los directorios), SIN pasar por
    /// fallos ni por la semántica atómica: para preparar escenarios de test
    /// (un `.origami` roto, un `meta.json` a mano).
    pub fn put(&self, path: &VPath, bytes: &[u8]) {
        let mut st = self.state.borrow_mut();
        let now = st.now;
        let mut dir = path.parent();
        while let Some(d) = dir {
            st.dirs.entry(d.to_key()).or_insert(now);
            dir = d.parent();
        }
        st.files.insert(path.to_key(), FileEntry { bytes: bytes.to_vec(), modified: now });
    }

    /// Lectura directa para aserciones (no cuenta como lectura ni falla).
    pub fn peek(&self, path: &VPath) -> Option<Vec<u8>> {
        self.state.borrow().files.get(&path.to_key()).map(|f| f.bytes.clone())
    }

    /// Todas las rutas de archivo, ordenadas (para comprobar que no queda residuo).
    pub fn file_keys(&self) -> Vec<String> {
        self.state.borrow().files.keys().cloned().collect()
    }

    pub fn dir_keys(&self) -> Vec<String> {
        self.state.borrow().dirs.keys().filter(|k| !k.is_empty()).cloned().collect()
    }
}

fn tmp_key(key: &str) -> String {
    format!("{key}.crash.tmp")
}

fn parent_key(key: &str) -> String {
    key.rsplit_once('/').map(|(p, _)| p.to_string()).unwrap_or_default()
}

impl State {
    /// Busca (y consume) un fallo para `(op, key)`.
    fn take_fault(&mut self, op: Op, key: &str) -> Option<Fault> {
        let i = self.rules.iter().position(|r| r.op == op && key.ends_with(&r.suffix))?;
        let fault = self.rules[i].fault.clone();
        match &mut self.rules[i].remaining {
            Some(1) => {
                self.rules.remove(i);
            }
            Some(n) => *n -= 1,
            None => {}
        }
        Some(fault)
    }
}

fn fault_error(f: &Fault) -> VfsError {
    match f {
        Fault::Quota => VfsError::QuotaExceeded,
        Fault::Permission => VfsError::PermissionDenied,
        Fault::Io(e) => VfsError::Io(e.clone()),
        Fault::TruncatedWrite { .. } | Fault::BeforeRename => {
            VfsError::Io("escritura interrumpida".to_string())
        }
    }
}

impl Vfs for MemVfs {
    async fn read(&self, path: &VPath) -> Result<Option<Vec<u8>>, VfsError> {
        let key = path.to_key();
        let mut st = self.state.borrow_mut();
        *st.reads.entry(key.clone()).or_insert(0) += 1;
        if let Some(f) = st.take_fault(Op::Read, &key) {
            return Err(fault_error(&f));
        }
        if st.dirs.contains_key(&key) {
            return Err(VfsError::Io("es un directorio".to_string()));
        }
        Ok(st.files.get(&key).map(|f| f.bytes.clone()))
    }

    async fn write_atomic(&self, path: &VPath, bytes: &[u8]) -> Result<(), VfsError> {
        let key = path.to_key();
        *self.state.borrow_mut().writes.entry(key.clone()).or_insert(0) += 1;
        if path.is_root() {
            return Err(VfsError::Io("la raíz no es un archivo".to_string()));
        }
        let mut st = self.state.borrow_mut();
        let now = st.now;
        if !st.dirs.contains_key(&parent_key(&key)) {
            return Err(VfsError::NotFound);
        }
        if st.dirs.contains_key(&key) {
            return Err(VfsError::Io("es un directorio".to_string()));
        }
        if let Some(f) = st.take_fault(Op::Write, &key) {
            match &f {
                Fault::TruncatedWrite { after_bytes } => {
                    let n = (*after_bytes).min(bytes.len());
                    st.files.insert(
                        tmp_key(&key),
                        FileEntry { bytes: bytes[..n].to_vec(), modified: now },
                    );
                }
                Fault::BeforeRename => {
                    st.files
                        .insert(tmp_key(&key), FileEntry { bytes: bytes.to_vec(), modified: now });
                }
                _ => {}
            }
            return Err(fault_error(&f));
        }
        st.files.insert(key, FileEntry { bytes: bytes.to_vec(), modified: now });
        Ok(())
    }

    async fn write_atomic_cache(&self, path: &VPath, bytes: &[u8]) -> Result<(), VfsError> {
        self.state.borrow_mut().cache_writes += 1;
        self.write_atomic(path, bytes).await
    }

    async fn list_dir(&self, dir: &VPath) -> Result<Vec<DirEntry>, VfsError> {
        let key = dir.to_key();
        let mut st = self.state.borrow_mut();
        if let Some(f) = st.take_fault(Op::ListDir, &key) {
            return Err(fault_error(&f));
        }
        if !st.dirs.contains_key(&key) {
            return Err(VfsError::NotFound);
        }
        let prefix = if key.is_empty() { String::new() } else { format!("{key}/") };
        let direct = |k: &String| -> Option<String> {
            let rest = k.strip_prefix(&prefix)?;
            (!rest.is_empty() && !rest.contains('/')).then(|| rest.to_string())
        };
        let mut out: BTreeSet<DirEntry> = BTreeSet::new();
        for k in st.files.keys() {
            if let Some(name) = direct(k) {
                out.insert(DirEntry { name, is_dir: false });
            }
        }
        for k in st.dirs.keys() {
            if let Some(name) = direct(k) {
                out.insert(DirEntry { name, is_dir: true });
            }
        }
        Ok(out.into_iter().collect())
    }

    async fn create_dir_all(&self, dir: &VPath) -> Result<(), VfsError> {
        let mut st = self.state.borrow_mut();
        let now = st.now;
        let mut cur = Some(dir.clone());
        while let Some(d) = cur {
            let key = d.to_key();
            if st.files.contains_key(&key) {
                return Err(VfsError::Io("ya existe un archivo con ese nombre".to_string()));
            }
            st.dirs.entry(key).or_insert(now);
            cur = d.parent();
        }
        Ok(())
    }

    async fn remove_file(&self, path: &VPath) -> Result<(), VfsError> {
        let key = path.to_key();
        let mut st = self.state.borrow_mut();
        if let Some(f) = st.take_fault(Op::Remove, &key) {
            return Err(fault_error(&f));
        }
        st.files.remove(&key).map(|_| ()).ok_or(VfsError::NotFound)
    }

    async fn remove_dir_all(&self, dir: &VPath) -> Result<(), VfsError> {
        let key = dir.to_key();
        let mut st = self.state.borrow_mut();
        if let Some(f) = st.take_fault(Op::Remove, &key) {
            return Err(fault_error(&f));
        }
        if key.is_empty() || !st.dirs.contains_key(&key) {
            return Err(if key.is_empty() {
                VfsError::PermissionDenied
            } else {
                VfsError::NotFound
            });
        }
        let prefix = format!("{key}/");
        st.files.retain(|k, _| !k.starts_with(&prefix));
        st.dirs.retain(|k, _| k != &key && !k.starts_with(&prefix));
        Ok(())
    }

    async fn modified_ms(&self, path: &VPath) -> Result<Option<UtcMillis>, VfsError> {
        let key = path.to_key();
        let st = self.state.borrow();
        Ok(st
            .files
            .get(&key)
            .map(|f| f.modified)
            .or_else(|| st.dirs.get(&key).copied())
            .map(UtcMillis))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_on::block_on;

    fn p(parts: &[&str]) -> VPath {
        VPath::from_segments(parts).unwrap()
    }

    fn run<T>(f: impl std::future::Future<Output = T>) -> T {
        block_on(f).unwrap()
    }

    #[test]
    fn lectura_de_lo_que_no_existe_es_none_no_error() {
        let v = MemVfs::new();
        assert_eq!(run(v.read(&p(&["nada"]))), Ok(None));
        assert_eq!(run(v.modified_ms(&p(&["nada"]))), Ok(None));
    }

    #[test]
    fn escribir_leer_y_reemplazar() {
        let v = MemVfs::new();
        run(v.write_atomic(&p(&["a.txt"]), b"uno")).unwrap();
        assert_eq!(run(v.read(&p(&["a.txt"]))), Ok(Some(b"uno".to_vec())));
        run(v.write_atomic(&p(&["a.txt"]), b"dos")).unwrap();
        assert_eq!(run(v.read(&p(&["a.txt"]))), Ok(Some(b"dos".to_vec())));
    }

    #[test]
    fn el_padre_debe_existir_como_en_disco() {
        let v = MemVfs::new();
        assert_eq!(run(v.write_atomic(&p(&["d", "a.txt"]), b"x")), Err(VfsError::NotFound));
        run(v.create_dir_all(&p(&["d"]))).unwrap();
        run(v.write_atomic(&p(&["d", "a.txt"]), b"x")).unwrap();
    }

    #[test]
    fn create_dir_all_crea_los_padres_y_es_idempotente() {
        let v = MemVfs::new();
        run(v.create_dir_all(&p(&["a", "b", "c"]))).unwrap();
        run(v.create_dir_all(&p(&["a", "b", "c"]))).unwrap();
        assert_eq!(v.dir_keys(), vec!["a", "a/b", "a/b/c"]);
        run(v.write_atomic(&p(&["a", "f"]), b"x")).unwrap();
        assert!(run(v.create_dir_all(&p(&["a", "f", "z"]))).is_err(), "un archivo estorba");
    }

    /// `list_dir` distingue archivos de carpetas y NO es recursivo.
    #[test]
    fn list_dir_distingue_archivos_y_carpetas() {
        let v = MemVfs::new();
        run(v.create_dir_all(&p(&["raiz", "sub"]))).unwrap();
        run(v.write_atomic(&p(&["raiz", "f.txt"]), b"x")).unwrap();
        run(v.write_atomic(&p(&["raiz", "sub", "hondo.txt"]), b"x")).unwrap();
        run(v.write_atomic(&p(&["otro.txt"]), b"x")).unwrap();
        let mut e = run(v.list_dir(&p(&["raiz"]))).unwrap();
        e.sort();
        assert_eq!(
            e,
            vec![
                DirEntry { name: "f.txt".into(), is_dir: false },
                DirEntry { name: "sub".into(), is_dir: true },
            ]
        );
        let raiz = run(v.list_dir(&VPath::root())).unwrap();
        assert_eq!(raiz.len(), 2, "raiz (carpeta) y otro.txt: {raiz:?}");
        assert_eq!(run(v.list_dir(&p(&["no-existe"]))), Err(VfsError::NotFound));
    }

    #[test]
    fn borrar_archivos_y_carpetas() {
        let v = MemVfs::new();
        run(v.create_dir_all(&p(&["d", "s"]))).unwrap();
        run(v.write_atomic(&p(&["d", "a"]), b"x")).unwrap();
        run(v.write_atomic(&p(&["d", "s", "b"]), b"x")).unwrap();
        run(v.write_atomic(&p(&["dd"]), b"no me borres")).unwrap();
        assert_eq!(run(v.remove_file(&p(&["d", "nada"]))), Err(VfsError::NotFound));
        run(v.remove_file(&p(&["d", "a"]))).unwrap();
        run(v.remove_dir_all(&p(&["d"]))).unwrap();
        assert_eq!(v.file_keys(), vec!["dd"], "`dd` empieza igual que `d` pero NO es hijo");
        assert_eq!(run(v.remove_dir_all(&p(&["d"]))), Err(VfsError::NotFound));
        assert!(run(v.remove_dir_all(&VPath::root())).is_err(), "la raíz no se borra");
    }

    #[test]
    fn las_fechas_las_pone_el_reloj_del_disco() {
        let v = MemVfs::new();
        v.set_now(1_000);
        run(v.write_atomic(&p(&["a"]), b"x")).unwrap();
        v.set_now(2_000);
        run(v.write_atomic(&p(&["b"]), b"x")).unwrap();
        assert_eq!(run(v.modified_ms(&p(&["a"]))), Ok(Some(UtcMillis(1_000))));
        assert_eq!(run(v.modified_ms(&p(&["b"]))), Ok(Some(UtcMillis(2_000))));
    }

    #[test]
    fn cuenta_las_lecturas_por_sufijo() {
        let v = MemVfs::new();
        v.put(&p(&["x", "meta.json"]), b"{}");
        v.put(&p(&["x", "project.origami"]), b"{}");
        run(v.read(&p(&["x", "meta.json"]))).unwrap();
        run(v.read(&p(&["x", "meta.json"]))).unwrap();
        run(v.read(&p(&["x", "project.origami"]))).unwrap();
        assert_eq!(v.read_count("meta.json"), 2);
        assert_eq!(v.read_count("project.origami"), 1);
        v.reset_read_counts();
        assert_eq!(v.read_count("meta.json"), 0);
    }

    /// PS-ATOM-1 (base): tras un fallo inyectado el contenido anterior sigue íntegro.
    #[test]
    fn un_fallo_a_mitad_de_escritura_deja_el_contenido_anterior() {
        let v = MemVfs::new();
        run(v.write_atomic(&p(&["a.json"]), b"VERSION-VIEJA")).unwrap();

        v.inject(Op::Write, "a.json", Fault::TruncatedWrite { after_bytes: 4 }, Some(1));
        assert!(run(v.write_atomic(&p(&["a.json"]), b"VERSION-NUEVA")).is_err());
        assert_eq!(v.peek(&p(&["a.json"])), Some(b"VERSION-VIEJA".to_vec()));
        assert_eq!(v.peek(&p(&["a.json.crash.tmp"])), Some(b"VERS".to_vec()), "huérfano truncado");

        v.inject(Op::Write, "a.json", Fault::BeforeRename, Some(1));
        assert!(run(v.write_atomic(&p(&["a.json"]), b"VERSION-NUEVA")).is_err());
        assert_eq!(v.peek(&p(&["a.json"])), Some(b"VERSION-VIEJA".to_vec()));
        assert_eq!(v.peek(&p(&["a.json.crash.tmp"])), Some(b"VERSION-NUEVA".to_vec()));

        // Sin fallo programado, la siguiente escritura funciona.
        run(v.write_atomic(&p(&["a.json"]), b"VERSION-NUEVA")).unwrap();
        assert_eq!(v.peek(&p(&["a.json"])), Some(b"VERSION-NUEVA".to_vec()));
    }

    #[test]
    fn cuota_io_y_permisos_se_inyectan_en_cada_operacion() {
        let v = MemVfs::new();
        v.put(&p(&["d", "a"]), b"x");
        v.inject(Op::Write, "a", Fault::Quota, Some(1));
        assert_eq!(run(v.write_atomic(&p(&["d", "a"]), b"y")), Err(VfsError::QuotaExceeded));
        assert_eq!(v.peek(&p(&["d", "a"])), Some(b"x".to_vec()), "nada cambió");

        v.inject(Op::Read, "a", Fault::Io("disco roto".into()), Some(1));
        assert_eq!(run(v.read(&p(&["d", "a"]))), Err(VfsError::Io("disco roto".into())));
        assert!(run(v.read(&p(&["d", "a"]))).is_ok(), "el fallo era de una sola vez");

        v.inject(Op::Remove, "a", Fault::Permission, None);
        assert_eq!(run(v.remove_file(&p(&["d", "a"]))), Err(VfsError::PermissionDenied));
        assert_eq!(run(v.remove_file(&p(&["d", "a"]))), Err(VfsError::PermissionDenied), "siempre");
        v.clear_faults();
        run(v.remove_file(&p(&["d", "a"]))).unwrap();

        v.inject(Op::ListDir, "d", Fault::Io("x".into()), Some(1));
        assert!(run(v.list_dir(&p(&["d"]))).is_err());
        assert!(run(v.list_dir(&p(&["d"]))).is_ok());
    }

    #[test]
    fn el_fallo_solo_afecta_a_la_ruta_que_coincide() {
        let v = MemVfs::new();
        v.inject(Op::Write, "meta.json", Fault::Quota, None);
        run(v.write_atomic(&p(&["project.origami"]), b"ok")).unwrap();
        assert!(run(v.write_atomic(&p(&["meta.json"]), b"no")).is_err());
    }
}
