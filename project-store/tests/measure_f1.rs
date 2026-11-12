//! Medición del gate F1 (T5.2): `list` de 200 proyectos y tamaños reales.
//!
//! NO corre por defecto. Para medir (el coste de la lógica sin disco, en release):
//!
//! ```text
//! cargo test -p project-store --release --test measure_f1 -- --ignored --nocapture
//! ```
//!
//! OJO: sobre `MemVfs` esto mide la LÓGICA (parseo de `meta.json`, orden,
//! comprobaciones), no el disco. El umbral (M-F1) de la spec —`list` de 200
//! proyectos ≤ 100 ms— se refiere a escritorio con tempdir; esa parte se mide en
//! F2 con `StdVfs` (T10.1). Aquí se confirma que la parte de lógica deja casi
//! todo el presupuesto al disco.

use project_store::block_on::block_on;
use project_store::contract::{new_store, random_document};
use project_store::{MemVfs, ProjectId, ThumbPolicy, VPath, Vfs};
use std::time::Instant;

fn path(id: ProjectId, name: &str) -> VPath {
    VPath::root().join(&id.as_dir_name()).unwrap().join(name).unwrap()
}

async fn len_of(vfs: &MemVfs, id: ProjectId, name: &str) -> usize {
    vfs.read(&path(id, name)).await.unwrap().map_or(0, |b| b.len())
}

#[test]
#[ignore = "medición: usar --release --ignored --nocapture"]
fn list_de_200_proyectos_y_tamanos_reales() {
    block_on(async {
        let (store, _) = new_store(MemVfs::new()).await;

        // Mezcla realista: la mayoría pequeños, algunos grandes (900 pliegues = el
        // peor caso medido en el diseño).
        let tamanos = [10usize, 10, 10, 100, 100, 900];
        let mut ids = Vec::new();
        let t = Instant::now();
        for i in 0..200 {
            let meta = store.create(None).await.unwrap();
            let doc = random_document(1000 + i as u64, tamanos[i % tamanos.len()]);
            store
                .save(meta.id, &doc, None, None, ThumbPolicy::regenerate())
                .await
                .unwrap();
            ids.push((meta.id, tamanos[i % tamanos.len()]));
        }
        println!("MEDIDA crear+guardar 200 proyectos (con miniatura): {:?}", t.elapsed());

        // list con meta.json válido (el camino normal).
        store.vfs().reset_read_counts();
        let mut mejor = std::time::Duration::MAX;
        for _ in 0..20 {
            let t = Instant::now();
            let l = store.list().await.unwrap();
            mejor = mejor.min(t.elapsed());
            assert_eq!(l.len(), 200);
        }
        println!("MEDIDA list(200), meta.json válidos (mejor de 20): {mejor:?}");
        println!(
            "MEDIDA lecturas por list: project.origami={} meta.json={} thumb.png={}",
            store.vfs().read_count("project.origami") / 20,
            store.vfs().read_count("meta.json") / 20,
            store.vfs().read_count("thumb.png") / 20
        );

        // Peor caso: se pierden TODOS los meta.json y hay que reconstruir los 200.
        for (id, _) in &ids {
            store.vfs().remove_file(&path(*id, "meta.json")).await.unwrap();
        }
        let t = Instant::now();
        let l = store.list().await.unwrap();
        println!("MEDIDA list(200) reconstruyendo TODOS los meta.json: {:?}", t.elapsed());
        assert_eq!(l.len(), 200);

        // Tamaños reales por número de pliegues.
        for n in [10usize, 100, 900] {
            let (id, _) = ids.iter().find(|(_, t)| *t == n).unwrap();
            println!(
                "MEDIDA tamaños con {n:>3} pliegues: project.origami={} B, meta.json={} B, thumb.png={} B",
                len_of(store.vfs(), *id, "project.origami").await,
                len_of(store.vfs(), *id, "meta.json").await,
                len_of(store.vfs(), *id, "thumb.png").await
            );
        }
        let vacio = store.create(None).await.unwrap();
        println!(
            "MEDIDA proyecto vacío: project.origami={} B, meta.json={} B, thumb.png={} B",
            len_of(store.vfs(), vacio.id, "project.origami").await,
            len_of(store.vfs(), vacio.id, "meta.json").await,
            len_of(store.vfs(), vacio.id, "thumb.png").await
        );
    })
    .unwrap();
}
