//! Caché de la PISTA de plegado en disco (solo escritorio; cambio `estado-plano-con-capas`).
//!
//! La pista de un patrón complejo tarda minutos en calcularse: se guarda junto a los datos de la
//! aplicación (`<datos>/Origami Patterns/cache/pistas`), NUNCA dentro del `.origami` ni marcando el
//! proyecto como modificado, y se reutiliza al reabrir.
//!
//! * CLAVE = la huella del patrón (`EditorDocument::validation_hash`) + la versión del protocolo
//!   (`PROTOCOL`) + la del generador ([`GENERATOR_VERSION`]): cualquiera que cambie deja el archivo
//!   viejo sin uso (se ignora y se expulsa con el tiempo).
//! * CONTENIDO = los mismos mensajes del protocolo (`track_messages`) que ya viajan del worker a
//!   la ventana, con una cabecera (magia, versiones, huella, longitud y suma de comprobación).
//! * LECTURA TOLERANTE: un archivo truncado, corrupto, de otra versión o de otra huella se IGNORA
//!   (`None`): el llamador recalcula. Nunca entra en pánico ni devuelve una pista a medias.
//! * ESCRITURA ATÓMICA: se escribe un temporal y se renombra; un corte a mitad no deja un archivo
//!   válido a medias.
//! * LÍMITE de tamaño total con expulsión de lo MÁS ANTIGUO (por fecha de modificación, que cada
//!   lectura exitosa refresca).
//!
//! La E/S de disco NUNCA corre en el hilo de la ventana: la usa la tarea de cálculo
//! (`final_figure::backend`).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use engine::fold_track::{FoldTrack, TrackStatus};
use figure_protocol::{decode, encode, track_messages, TrackAssembler, WorkerMsg, PROTOCOL};

/// Versión del GENERADOR de pistas. Se sube a mano cuando el motor cambia lo que calcula para un
/// mismo patrón (una pista vieja dejaría de ser la que se calcularía hoy).
///
/// * 2: la figura ya no pierde celdas finas del overlay y el final de cada etapa sale de los
///   mínimos locales cerca de su hito (la grulla por el camino de la app pasa de `Partial` a
///   `Complete`).
/// * 3: en la pista por etapas lo quieto de los pliegues simples sigue la interpolación entre sus
///   hitos (el orden de capas esperado es el físico) y solo se marca el traspaso con corte de más
///   de 5 grosores entre capas que no se tocan en ningún hito del tramo.
/// * 4: el Cholesky en perfil suma su producto escalar con 8 acumuladores (otro redondeo; mismos
///   pasos de Gauss-Newton, ±3 fotogramas de relleno de un salto en el waterbomb 3).
/// * 5: cada etapa de la pista por etapas se calcula en el marco propio de su hito (en paralelo)
///   y se coloca al armar la pista: la grulla da 1313 fotogramas en vez de 1311.
/// * 6: sin guía ni atado, cada equilibrio de una etapa arranca extrapolado de los dos anteriores
///   (otros iterados y fotogramas de relleno; la grulla da 1366 fotogramas).
/// * 7: el producto escalar del Cholesky en perfil suma con 4 acumuladores (otro redondeo).
/// * 8: el traspaso y el estirado de cada etapa se miden en su marco propio, al terminarla.
/// * 9: la figura y la pista se calculan sobre la numeración CANÓNICA (geométrica) del patrón y
///   sus índices se traducen a los del documento: la misma pista con cualquier numeración.
/// * 10: una etapa que no llega a su hito se fusiona con las menos plegadas (pistas que antes
///   eran parciales salen completas).
/// * 11: los pliegues simples se GENERAN (giro rígido del grupo, interpolación de lo quieto y
///   franja de la bisagra relajada en local) y solo si estiran el papel se resuelven como antes.
/// * 12: el tramo que el resolvedor físico no consigue sale como TRAMO APROXIMADO (movimiento
///   geométrico entre sus dos hitos): GenericMan16 y Bookman dan pista completa. Las pistas con
///   tramos aproximados SE CACHEAN (son deterministas y evitan recalcular).
/// * 13: el tramo aproximado por caras mueve PANELES rígidos (caras unidas por aristas que el
///   tramo no pliega) y se prefiere a la interpolación lineal si estira de forma admisible: sin
///   pliegues fantasma en Bookman y GenericMan16.
/// * 14: la etapa que el resolvedor físico no consigue intenta antes el RESCATE con caras rígidas
///   (muelle hacia el hito con `kf` ×100): unas salen certificadas y otras aproximadas con menos
///   estirado (Bookman, dragón, checkerboards).
/// * 15: más tope de trabajo para la barra y para el rescate: colapsos que se interpolaban y
///   estiraban el papel un 30 % llegan con un 4 % (figuras con crestas en el lomo).
/// * 16: pista rápida; los patrones que pliegan sin estirar el papel ya no pasan por la física.
/// * 17: la pista rápida calcula más fotogramas de los que guarda: en los patrones de miles de caras
///   salen otros, repartidos por el recorrido, y algunas que se rechazaban salen completas.
pub const GENERATOR_VERSION: u32 = 17;

/// Límite por defecto del tamaño total de la caché (bytes).
pub const DEFAULT_LIMIT_BYTES: u64 = 256 * 1024 * 1024;

const MAGIC: &[u8; 4] = b"OPTK";
/// magia + generador + protocolo + huella + longitud + suma.
const HEADER_LEN: usize = 4 + 4 + 4 + 8 + 8 + 8;
const EXTENSION: &str = "pista";

/// La carpeta de la caché de pistas dentro de los datos de la aplicación (`None` si el sistema
/// no dice dónde están los datos).
pub fn default_dir(data_dir: Option<&Path>) -> Option<PathBuf> {
    data_dir.map(|d| d.join(project_store::root::APP_DIR).join("cache").join("pistas"))
}

/// La caché de pistas de una carpeta, con su límite.
#[derive(Debug, Clone)]
pub struct TrackDiskCache {
    dir: PathBuf,
    limit_bytes: u64,
}

impl TrackDiskCache {
    pub fn new(dir: PathBuf, limit_bytes: u64) -> TrackDiskCache {
        TrackDiskCache { dir, limit_bytes }
    }

    /// El archivo de la pista del patrón de huella `hash`.
    pub fn path_of(&self, hash: u64) -> PathBuf {
        self.dir.join(format!("g{GENERATOR_VERSION}-p{PROTOCOL}-{hash:016x}.{EXTENSION}"))
    }

    /// Guarda una pista COMPLETA (las demás no se cachean) y expulsa lo más antiguo hasta cumplir
    /// el límite. Atómico.
    pub fn store(&self, hash: u64, track: &FoldTrack) -> io::Result<()> {
        let invalid = |why: &str| io::Error::new(io::ErrorKind::InvalidInput, why.to_string());
        if track.status != TrackStatus::Complete {
            return Err(invalid("solo se guardan pistas completas"));
        }
        let payload = encode(&track_messages(0, track));
        if payload.is_empty() {
            return Err(invalid("la pista no se pudo codificar"));
        }
        let mut bytes = Vec::with_capacity(HEADER_LEN + payload.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&GENERATOR_VERSION.to_le_bytes());
        bytes.extend_from_slice(&PROTOCOL.to_le_bytes());
        bytes.extend_from_slice(&hash.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&checksum(&payload).to_le_bytes());
        bytes.extend_from_slice(&payload);
        if bytes.len() as u64 > self.limit_bytes {
            return Err(invalid("la pista no cabe en el limite de la cache"));
        }
        fs::create_dir_all(&self.dir)?;
        let path = self.path_of(hash);
        let tmp = self.dir.join(format!(".{hash:016x}.{}.tmp", std::process::id()));
        let written = (|| {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            fs::rename(&tmp, &path)
        })();
        if written.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        written?;
        self.evict(&path);
        Ok(())
    }

    /// La pista guardada del patrón `hash`, o `None` si no hay o no es de fiar.
    pub fn load(&self, hash: u64) -> Option<FoldTrack> {
        let path = self.path_of(hash);
        let track = parse(&fs::read(&path).ok()?, hash)?;
        // Una pista que se usa no es «antigua»: la lectura refresca su fecha.
        if let Ok(file) = fs::File::options().write(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        Some(track)
    }

    /// Tamaño total de lo que hay en la caché (bytes).
    pub fn total_bytes(&self) -> u64 {
        self.entries().iter().map(|e| e.1).sum()
    }

    /// Los archivos de pista: fecha, tamaño y ruta.
    fn entries(&self) -> Vec<(SystemTime, u64, PathBuf)> {
        let Ok(dir) = fs::read_dir(&self.dir) else { return Vec::new() };
        dir.filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == EXTENSION))
            .filter_map(|e| {
                let meta = e.metadata().ok()?;
                Some((meta.modified().ok()?, meta.len(), e.path()))
            })
            .collect()
    }

    /// Borra lo más antiguo hasta cumplir el límite; `keep` (lo recién guardado) no se toca.
    fn evict(&self, keep: &Path) {
        let mut entries = self.entries();
        let mut total: u64 = entries.iter().map(|e| e.1).sum();
        entries.sort_by_key(|e| e.0);
        for (_, size, path) in entries {
            if total <= self.limit_bytes {
                break;
            }
            if path != keep && fs::remove_file(&path).is_ok() {
                total -= size;
            }
        }
    }
}

/// Lee los `N` bytes de `bytes` desde `at` como entero pequeño.
fn le<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at + N)?.try_into().ok()
}

/// La pista de un archivo, si es de ESTA versión, de ESTA huella y está íntegro.
fn parse(bytes: &[u8], hash: u64) -> Option<FoldTrack> {
    if bytes.get(..4)? != MAGIC {
        return None;
    }
    let generator = u32::from_le_bytes(le(bytes, 4)?);
    let protocol = u32::from_le_bytes(le(bytes, 8)?);
    let stored_hash = u64::from_le_bytes(le(bytes, 12)?);
    let len = u64::from_le_bytes(le(bytes, 20)?);
    let sum = u64::from_le_bytes(le(bytes, 28)?);
    let payload = bytes.get(HEADER_LEN..)?;
    if generator != GENERATOR_VERSION
        || protocol != PROTOCOL
        || stored_hash != hash
        || len != payload.len() as u64
        || sum != checksum(payload)
    {
        return None;
    }
    let messages: Vec<WorkerMsg> = decode(payload).ok()?;
    let mut assembler = TrackAssembler::new();
    let mut track = None;
    for message in &messages {
        if let Some(done) = assembler.push(message) {
            track = Some(done);
        }
    }
    track.filter(|t| t.status == TrackStatus::Complete && t.frame_count() > 0)
}

/// Suma de comprobación (FNV-1a de 64 bits) de los bytes.
fn checksum(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track_view::tests::track_of;
    use std::sync::OnceLock;

    fn real_track() -> &'static FoldTrack {
        static T: OnceLock<FoldTrack> = OnceLock::new();
        T.get_or_init(|| track_of(&editor_core::generators::waterbomb(3, 1.0).unwrap()))
    }

    fn cache(dir: &Path, limit: u64) -> TrackDiskCache {
        TrackDiskCache::new(dir.join("pistas"), limit)
    }

    /// GARANTIZA: la caché va dentro de los datos de la app, en una subcarpeta propia, y sin
    /// datos del sistema no hay caché.
    #[test]
    fn the_cache_lives_in_its_own_subfolder_of_the_app_data() {
        let dir = default_dir(Some(Path::new("/datos"))).unwrap();
        assert_eq!(dir, Path::new("/datos").join("Origami Patterns").join("cache").join("pistas"));
        assert_eq!(default_dir(None), None);
    }

    /// GARANTIZA: lo guardado vuelve IGUAL (bit a bit en los fotogramas y en las métricas).
    #[test]
    fn a_stored_track_comes_back_identical() {
        let t = tempfile::tempdir().unwrap();
        let c = cache(t.path(), DEFAULT_LIMIT_BYTES);
        assert!(c.load(7).is_none(), "vacía: no hay nada");
        c.store(7, real_track()).unwrap();
        assert_eq!(c.load(7).as_ref(), Some(real_track()));
    }

    /// GARANTIZA: otra huella no encuentra la pista de la primera.
    #[test]
    fn another_pattern_does_not_find_it() {
        let t = tempfile::tempdir().unwrap();
        let c = cache(t.path(), DEFAULT_LIMIT_BYTES);
        c.store(7, real_track()).unwrap();
        assert!(c.load(8).is_none());
    }

    /// GARANTIZA: solo se cachean pistas completas.
    #[test]
    fn only_complete_tracks_are_stored() {
        let t = tempfile::tempdir().unwrap();
        let c = cache(t.path(), DEFAULT_LIMIT_BYTES);
        let mut partial = real_track().clone();
        partial.status = TrackStatus::Unavailable {
            reason: engine::fold_track::TrackLimit::BudgetExhausted { t_reached: 0.5 },
        };
        assert!(c.store(1, &partial).is_err());
        assert!(c.load(1).is_none());
        assert_eq!(c.total_bytes(), 0, "no deja nada");
    }

    /// GARANTIZA: un archivo truncado, con basura o con un byte cambiado se ignora, sin pánico.
    #[test]
    fn a_corrupt_file_is_ignored() {
        let t = tempfile::tempdir().unwrap();
        let c = cache(t.path(), DEFAULT_LIMIT_BYTES);
        c.store(7, real_track()).unwrap();
        let path = c.path_of(7);
        let good = fs::read(&path).unwrap();
        for (name, bad) in [
            ("vacio", Vec::new()),
            ("truncado", good[..good.len() / 2].to_vec()),
            ("solo cabecera", good[..HEADER_LEN].to_vec()),
            ("basura", vec![0xAB; 500]),
            ("byte cambiado", {
                let mut b = good.clone();
                let mid = b.len() / 2;
                b[mid] ^= 0xFF;
                b
            }),
            ("bytes sobrantes", {
                let mut b = good.clone();
                b.extend_from_slice(b"cola");
                b
            }),
        ] {
            fs::write(&path, &bad).unwrap();
            assert!(c.load(7).is_none(), "{name}");
        }
    }

    /// GARANTIZA: un archivo de otra versión (generador o protocolo) se ignora.
    #[test]
    fn a_file_of_another_version_is_ignored() {
        let t = tempfile::tempdir().unwrap();
        let c = cache(t.path(), DEFAULT_LIMIT_BYTES);
        c.store(7, real_track()).unwrap();
        let path = c.path_of(7);
        let good = fs::read(&path).unwrap();
        for offset in [4, 8] {
            let mut b = good.clone();
            b[offset] ^= 1; // generador, luego protocolo
            fs::write(&path, &b).unwrap();
            assert!(c.load(7).is_none(), "version en el byte {offset}");
        }
        // el nombre lleva la versión: cambiarla busca OTRO archivo
        assert!(c.path_of(7).to_string_lossy().contains(&format!("g{GENERATOR_VERSION}")));
    }

    /// GARANTIZA: una pista guardada con el protocolo ANTERIOR (nombre y cabecera de entonces) no se
    /// lee ni da error: se recalcula, se guarda con el nombre nuevo y lo viejo se expulsa solo
    /// cuando falta sitio.
    #[test]
    fn a_track_stored_by_the_previous_protocol_is_recalculated_not_misread() {
        let t = tempfile::tempdir().unwrap();
        let c = cache(t.path(), DEFAULT_LIMIT_BYTES);
        c.store(7, real_track()).unwrap();
        let mut old = fs::read(c.path_of(7)).unwrap();
        old[8..12].copy_from_slice(&(PROTOCOL - 1).to_le_bytes());
        let old_path = c.path_of(7).with_file_name(format!(
            "g{GENERATOR_VERSION}-p{}-{:016x}.{EXTENSION}",
            PROTOCOL - 1,
            7u64
        ));
        fs::remove_file(c.path_of(7)).unwrap();
        fs::write(&old_path, &old).unwrap();
        // Con el nombre de ahora no hay nada que leer...
        assert!(c.load(7).is_none(), "una pista del protocolo anterior no se lee");
        // ...y aunque alguien la copie al nombre de ahora, la cabecera la delata.
        fs::copy(&old_path, c.path_of(7)).unwrap();
        assert!(c.load(7).is_none(), "la cabecera lleva el protocolo anterior");
        // Recalcular y guardar funciona y no toca lo viejo.
        c.store(7, real_track()).unwrap();
        assert!(c.load(7).is_some());
        assert!(old_path.exists());
        // Lo viejo cuenta para el limite: es lo mas antiguo y es lo primero que se expulsa.
        let size = fs::metadata(c.path_of(7)).unwrap().len();
        let small = cache(t.path(), size + 10);
        small.store(9, real_track()).unwrap();
        assert!(!old_path.exists(), "la pista del protocolo anterior se expulsa");
    }

    /// GARANTIZA: un archivo copiado con el nombre de otra huella no se acepta.
    #[test]
    fn a_file_renamed_to_another_pattern_is_ignored() {
        let t = tempfile::tempdir().unwrap();
        let c = cache(t.path(), DEFAULT_LIMIT_BYTES);
        c.store(7, real_track()).unwrap();
        fs::copy(c.path_of(7), c.path_of(9)).unwrap();
        assert!(c.load(9).is_none(), "la huella de la cabecera no es la del nombre");
        assert!(c.load(7).is_some());
    }

    /// GARANTIZA: la escritura es atómica (no queda temporal) y no pisa lo bueno si falla.
    #[test]
    fn writing_leaves_no_temporary_file() {
        let t = tempfile::tempdir().unwrap();
        let c = cache(t.path(), DEFAULT_LIMIT_BYTES);
        c.store(7, real_track()).unwrap();
        c.store(7, real_track()).unwrap();
        let names: Vec<String> = fs::read_dir(t.path().join("pistas"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 1, "{names:?}");
        assert!(names[0].ends_with(".pista"), "{names:?}");
    }

    /// GARANTIZA: con el límite superado se expulsa lo MÁS ANTIGUO y se conserva lo nuevo.
    #[test]
    fn the_oldest_entries_are_evicted_over_the_limit() {
        let t = tempfile::tempdir().unwrap();
        let size = {
            let c = cache(t.path(), u64::MAX);
            c.store(1, real_track()).unwrap();
            c.total_bytes()
        };
        let dir = t.path().join("pistas");
        fs::remove_dir_all(&dir).unwrap();
        // cabe y media: al guardar la tercera sobreviven las dos más recientes
        let limit = size * 2 + size / 2;
        let c = cache(t.path(), limit);
        for hash in [1u64, 2] {
            c.store(hash, real_track()).unwrap();
            // fechas distintas y crecientes aunque el disco redondee
            let when = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000 + hash * 10);
            fs::File::options()
                .write(true)
                .open(c.path_of(hash))
                .unwrap()
                .set_modified(when)
                .unwrap();
        }
        c.store(3, real_track()).unwrap();
        assert!(!c.path_of(1).exists(), "la más antigua se expulsó");
        assert!(c.path_of(2).exists() && c.path_of(3).exists(), "las recientes se conservan");
        assert!(c.total_bytes() <= limit);
    }

    /// GARANTIZA: una pista mayor que todo el límite no se guarda (ni borra lo demás).
    #[test]
    fn a_track_bigger_than_the_limit_is_not_stored() {
        let t = tempfile::tempdir().unwrap();
        let c = cache(t.path(), 100);
        assert!(c.store(1, real_track()).is_err());
        assert_eq!(c.total_bytes(), 0);
    }

    /// GARANTIZA: leer una entrada la rejuvenece (no se expulsa lo que se usa).
    #[test]
    fn reading_an_entry_refreshes_its_age() {
        let t = tempfile::tempdir().unwrap();
        let c = cache(t.path(), DEFAULT_LIMIT_BYTES);
        c.store(1, real_track()).unwrap();
        let old = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000);
        fs::File::options().write(true).open(c.path_of(1)).unwrap().set_modified(old).unwrap();
        assert!(c.load(1).is_some());
        let after = fs::metadata(c.path_of(1)).unwrap().modified().unwrap();
        assert!(after > old, "la lectura refresca la fecha");
    }

    /// GARANTIZA: sin carpeta (aún no creada) leer da `None` y guardar la crea.
    #[test]
    fn the_folder_is_created_on_the_first_store_not_on_load() {
        let t = tempfile::tempdir().unwrap();
        let c = cache(t.path(), DEFAULT_LIMIT_BYTES);
        assert!(c.load(1).is_none());
        assert!(!t.path().join("pistas").exists(), "leer no crea nada");
        c.store(1, real_track()).unwrap();
        assert!(t.path().join("pistas").is_dir());
    }

    /// GARANTIZA: la suma de comprobación cambia con un solo bit.
    #[test]
    fn the_checksum_notices_a_single_bit() {
        assert_ne!(checksum(b"abc"), checksum(b"abd"));
        assert_eq!(checksum(b"abc"), checksum(b"abc"));
    }

    /// SONDA (diagnóstico, a mano): una pista GUARDADA por la aplicación y su proyecto, para ver
    /// qué pinta la barra en cada tramo: los tramos aproximados y, por posiciones de la barra, el
    /// diedro de las aristas que no son pliegue («pliegues fantasma») y los triángulos en rojo.
    /// `SONDA_PISTA` = ruta de una COPIA del `.pista` (nombre `g<gen>-p<prot>-<huella>.pista`);
    /// `SONDA_PROYECTO` = ruta de una copia de su `project.origami`.
    /// `cargo test -p client -j 2 --lib probe_a_stored_track -- --ignored --nocapture`.
    #[test]
    #[ignore = "sonda local: lee una copia de una pista guardada y de su proyecto"]
    fn probe_a_stored_track() {
        use engine::fold_track::facets::{fold_edge_set, FlatEdges};
        let (Some(pista), Some(proyecto)) =
            (std::env::var_os("SONDA_PISTA"), std::env::var_os("SONDA_PROYECTO"))
        else {
            println!("SALTADA: faltan SONDA_PISTA y SONDA_PROYECTO");
            return;
        };
        let path = PathBuf::from(pista);
        let stem = path.file_stem().unwrap().to_string_lossy().to_string();
        let hash = u64::from_str_radix(stem.rsplit('-').next().unwrap(), 16).unwrap();
        let t = parse(&fs::read(&path).unwrap(), hash).expect("pista de esta version");
        let json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(proyecto).unwrap()).unwrap();
        let doc: editor_core::document::EditorDocument =
            serde_json::from_value(json["document"].clone()).unwrap();
        println!("huella del proyecto {:016x} (pista {hash:016x})", doc.validation_hash());
        let cp = doc.to_crease_pattern().unwrap();
        let m = &t.metrics;
        println!(
            "{} nodos, {} triangulos, {} fotogramas, {} etapas, {} pliegues M/V; fotogramas con rojo {}",
            t.node_count(),
            t.triangles.len(),
            t.frame_count(),
            m.stages,
            cp.creases.iter().filter(|c| c.assignment.is_fold()).count(),
            m.pen_frames
        );
        for a in &m.approximate {
            println!(
                "  APROX etapa {}/{} fotogramas {}..{} barra {:.3}..{:.3} op {:?} estirado {:.3} por_caras {}",
                a.stage,
                a.stages,
                a.frame_first,
                a.frame_last,
                t.arc[a.frame_first as usize],
                t.arc[a.frame_last as usize],
                a.op,
                a.strain_p99,
                a.by_face
            );
        }
        let flat = FlatEdges::new(&t, &fold_edge_set(&t, &cp));
        println!("| barra | fotograma | aprox | >1° | >5° | >15° | p50° | p99° | max° | rojos |");
        for step in 0..=40 {
            let u = step as f32 / 40.0;
            let (k0, k1, a) = t.locate(u).unwrap();
            let k = if a < 0.5 { k0 } else { k1 };
            let s = flat.stats(&t, k);
            let f = s.fractions();
            let approx = m
                .approximate
                .iter()
                .any(|x| (x.frame_first as usize..=x.frame_last as usize).contains(&k));
            println!(
                "| {u:.3} | {k} | {} | {:.1} % | {:.1} % | {:.1} % | {:.1} | {:.1} | {:.1} | {} |",
                if approx { "si" } else { "no" },
                100.0 * f[0],
                100.0 * f[1],
                100.0 * f[2],
                s.p50,
                s.p99,
                s.max,
                t.penetrating(k).len()
            );
        }
    }
}
