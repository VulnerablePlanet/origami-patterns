//! Medición del gate F2 (T10.1): `list` de 200 proyectos sobre DISCO REAL
//! (`StdVfs` + tempdir), con la insignia de bloqueo incluida (`FileLocks`).
//!
//! NO corre por defecto. Para medir, en release:
//!
//! ```text
//! cargo test -p project-store --release --test measure_f2 -- --ignored --nocapture
//! ```
//!
//! Umbral (PS-META-4): `list` de 200 proyectos ≤ 100 ms. Se miden DOS rutas:
//! la normal (todos los `meta.json` válidos) y la reconstrucción total (se han
//! perdido todos los `meta.json` y hay que releer los 200 `.origami`).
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
        let mut rebuild = Vec::new();
        for _ in 0..5 {
            for id in &ids {
                std::fs::remove_file(dir.path().join(id.as_dir_name()).join("meta.json")).unwrap();
            }
            let t = Instant::now();
            let l = store.list_with_locks(&yo).await.unwrap();
            rebuild.push(t.elapsed());
            assert_eq!(l.len(), 200);
        }
        let reconstruccion =
            resumen("RUTA RECONSTRUCCIÓN TOTAL list_with_locks(200), sin meta.json", rebuild);

        // ---- Dónde se va el tiempo de la reconstrucción: ¿leer+parsear o escribir?
        use project_store::{VPath, Vfs};
        let vfs = store.vfs();
        let ruta = |id: ProjectId, f: &str| {
            VPath::root().join(&id.as_dir_name()).unwrap().join(f).unwrap()
        };
        let t = Instant::now();
        for id in &ids {
            let b = vfs.read(&ruta(*id, "project.origami")).await.unwrap().unwrap();
            formats::project::load_project(std::str::from_utf8(&b).unwrap()).unwrap();
        }
        println!("MEDIDA (desglose) leer + parsear los 200 project.origami: {:?}", t.elapsed());
        let t = Instant::now();
        for id in &ids {
            vfs.write_atomic(&ruta(*id, "meta.json"), b"{}").await.unwrap();
        }
        println!(
            "MEDIDA (desglose) 200 escrituras atómicas pequeñas (tmp+fsync+rename): {:?}",
            t.elapsed()
        );

        let veredicto = |d: Duration| if d <= UMBRAL { "CUMPLE" } else { "NO CUMPLE" };
        println!(
            "VEREDICTO umbral {UMBRAL:?}: normal (mediana) {} · reconstrucción total (mediana) {}",
            veredicto(normal),
            veredicto(reconstruccion)
        );
    })
    .unwrap();
}
