//! Medición del gate F2 (T10.1): `list` de 200 proyectos sobre DISCO REAL
//! (`StdVfs` + tempdir), con la insignia de bloqueo incluida (`FileLocks`).
//!
//! NO corre por defecto. Para medir, en release:
//!
//! ```text
//! cargo test -p project-store --release --test measure_f2 -- --ignored --nocapture
//! ```
//!
//! Umbrales: ruta normal ≤ 100 ms (PS-META-4); reconstrucción con `list` SOLA
//! ≤ 300 ms (objetivo propio, decisión A: `list` no escribe, los `meta.json`
//! reconstruidos se persisten aparte y SIN fsync, y eso se mide por separado).
//!
//! Qué NO mide: caché de disco FRÍA (recién arrancado el equipo) ni un
//! antivirus agresivo: el tempdir está recién escrito, así que el sistema de
//! archivos lo tiene en caché. Se dice en el informe; no se maquilla.

#![cfg(not(target_arch = "wasm32"))]

use project_store::block_on::block_on;
use project_store::contract::random_document;
use project_store::{
    DirStore, FileLocks, LockHolder, Locks, ManualClock, ProjectId, RandomIdsForTests, StdVfs,
    ThumbPolicy, UtcMillis,
};
use std::time::{Duration, Instant};

const UMBRAL: Duration = Duration::from_millis(100);
/// Objetivo propio de la ruta de reconstrucción (`list` SOLA, sin escribir).
const UMBRAL_RECONSTRUCCION: Duration = Duration::from_millis(300);

fn holder(pid: u32) -> LockHolder {
    LockHolder { pid, instance_id: format!("i{pid}"), started_at: UtcMillis(1) }
}

fn resumen(nombre: &str, mut tiempos: Vec<Duration>) -> Duration {
    tiempos.sort();
    let mediana = tiempos[tiempos.len() / 2];
    println!(
        "MEDIDA {nombre}: min {:?} · mediana {:?} · max {:?} ({} ejecuciones)",
        tiempos[0],
        mediana,
        tiempos[tiempos.len() - 1],
        tiempos.len()
    );
    mediana
}

#[test]
#[ignore = "medición: usar --release --ignored --nocapture"]
fn list_de_200_proyectos_en_disco_real_con_insignia_de_bloqueo() {
    let dir = tempfile::tempdir().unwrap();
    let store = DirStore::new(
        StdVfs::new(dir.path()),
        ManualClock::new(1_800_000_000_000),
        RandomIdsForTests::new(2024),
    );
    let otra_ventana = FileLocks::new(dir.path(), holder(111));
    let yo = FileLocks::new(dir.path(), holder(222));

    block_on(async {
        store.init().await.unwrap();

        // Misma mezcla que el gate F1: la mayoría pequeños, algunos grandes.
        let tamanos = [10usize, 10, 10, 100, 100, 900];
        let mut ids: Vec<ProjectId> = Vec::new();
        let t = Instant::now();
        for i in 0..200 {
            let meta = store.create(None).await.unwrap();
            let doc = random_document(1000 + i as u64, tamanos[i % tamanos.len()]);
            store.save(meta.id, &doc, None, None, ThumbPolicy::regenerate()).await.unwrap();
            ids.push(meta.id);
        }
        println!("MEDIDA crear+guardar 200 proyectos en disco (con miniatura): {:?}", t.elapsed());

        // Realismo de la insignia: 20 proyectos se abrieron alguna vez (dejan un
        // archivo `lock` vacío al soltarse) y 5 están abiertos AHORA por otra ventana.
        for id in ids.iter().take(20) {
            otra_ventana.acquire(*id).await.unwrap();
            otra_ventana.release(*id).await;
        }
        for id in ids.iter().skip(20).take(5) {
            otra_ventana.acquire(*id).await.unwrap();
        }

        // ---- Ruta 1: normal (todos los meta.json válidos).
        let t = Instant::now();
        let primera = store.list_with_locks(&yo).await.unwrap();
        let primera_vez = t.elapsed();
        assert_eq!(primera.len(), 200);
        assert_eq!(primera.iter().filter(|p| p.locked_elsewhere).count(), 5);
        println!("MEDIDA list(200) con insignia, PRIMERA llamada: {primera_vez:?}");

        let mut con_insignia = Vec::new();
        let mut sin_insignia = Vec::new();
        for _ in 0..20 {
            let t = Instant::now();
            let l = store.list_with_locks(&yo).await.unwrap();
            con_insignia.push(t.elapsed());
            assert_eq!(l.len(), 200);
            let t = Instant::now();
            let l = store.list().await.unwrap();
            sin_insignia.push(t.elapsed());
            assert_eq!(l.len(), 200);
        }
        let normal = resumen("RUTA NORMAL list_with_locks(200), meta.json válidos", con_insignia);
        let solo_lista = resumen("      (referencia) list(200) SIN insignia", sin_insignia);
        println!("MEDIDA coste de la insignia (mediana): {:?}", normal.saturating_sub(solo_lista));

        // ---- Ruta 2: reconstrucción total (se pierden TODOS los meta.json).
        // Decisión A: `list` SOLO LEE. Se mide la lista sola y, aparte, la
        // persistencia posterior (escritura atómica SIN fsync).
        let fsyncs_antes = store.vfs().fsync_count();
        let mut rebuild = Vec::new();
        let mut persistencia = Vec::new();
        for _ in 0..5 {
            for id in &ids {
                std::fs::remove_file(dir.path().join(id.as_dir_name()).join("meta.json")).unwrap();
            }
            let t = Instant::now();
            let l = store.list_with_locks(&yo).await.unwrap();
            rebuild.push(t.elapsed());
            assert_eq!(l.len(), 200);
            assert!(l.iter().all(|p| p.cache_stale), "todos reconstruidos en memoria");
            assert!(
                ids.iter().all(|id| !dir.path().join(id.as_dir_name()).join("meta.json").exists()),
                "list no escribió ningún meta.json"
            );
            let metas: Vec<_> = l.into_iter().map(|p| p.meta).collect();
            let t = Instant::now();
            let n = store.persist_rebuilt_meta(&metas).await;
            persistencia.push(t.elapsed());
            assert_eq!(n, 200);
            assert_eq!(store.vfs().fsync_count(), fsyncs_antes, "persistir no pidió fsync");
        }
        let reconstruccion =
            resumen("RUTA RECONSTRUCCIÓN list_with_locks(200) SOLA, sin meta.json", rebuild);
        let persistir =
            resumen("PERSISTENCIA de 200 meta.json (tmp+rename SIN fsync), aparte", persistencia);
        // Tras persistir, la lista vuelve a la ruta normal.
        let t = Instant::now();
        let l = store.list_with_locks(&yo).await.unwrap();
        println!("MEDIDA list(200) tras persistir (vuelve a la ruta normal): {:?}", t.elapsed());
        assert!(l.iter().all(|p| !p.cache_stale));

        // ---- Referencia: ese mismo coste CON fsync (lo que era antes de la decisión A).
        use project_store::{VPath, Vfs};
        let vfs = store.vfs();
        let ruta = |id: ProjectId, f: &str| {
            VPath::root().join(&id.as_dir_name()).unwrap().join(f).unwrap()
        };
        let t = Instant::now();
        for id in &ids {
            vfs.write_atomic(&ruta(*id, "meta.json"), b"{}").await.unwrap();
        }
        println!("MEDIDA (referencia) 200 escrituras atómicas CON fsync: {:?}", t.elapsed());
        for id in &ids {
            // Se deja cada meta.json como estaba para no falsear lo que sigue.
            std::fs::remove_file(dir.path().join(id.as_dir_name()).join("meta.json")).unwrap();
        }
        let metas: Vec<_> = store.list().await.unwrap().into_iter().map(|p| p.meta).collect();
        store.persist_rebuilt_meta(&metas).await;

        // ---- Desglose de la lista sola: leer + parsear los 200 .origami.
        let t = Instant::now();
        for id in &ids {
            let b = vfs.read(&ruta(*id, "project.origami")).await.unwrap().unwrap();
            formats::project::load_project(std::str::from_utf8(&b).unwrap()).unwrap();
        }
        println!("MEDIDA (desglose) leer + parsear los 200 project.origami: {:?}", t.elapsed());

        let veredicto =
            |d: Duration, u: Duration| if d <= u { "CUMPLE" } else { "NO CUMPLE" };
        println!(
            "VEREDICTO normal (mediana) {:?} vs {UMBRAL:?}: {} · reconstrucción list SOLA (mediana) {:?} vs {UMBRAL_RECONSTRUCCION:?}: {} · persistencia aparte (mediana) {:?} (sin umbral)",
            normal,
            veredicto(normal, UMBRAL),
            reconstruccion,
            veredicto(reconstruccion, UMBRAL_RECONSTRUCCION),
            persistir
        );
    })
    .unwrap();
}
