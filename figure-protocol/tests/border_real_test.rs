//! Defectos de borde sobre patrones REALES (`engine::border_fold`), `#[ignore]`: lee los FOLD de
//! `ORIGAMI_FOLD_DIR` (ninguno vive en el repo; sin la variable, dice «OMITIDO» y sale).
//!
//! Esperado (tarea 2.3 de `secuencia-plegado-3d`): GM16, Bookman y la grulla, 0 avisos; Hu Tao,
//! las 4 tiras del borde (vértices 1-2, 4-5, 1001-1002 y 1004-1005) y ningún aviso en el vértice 3
//! (que SÍ pliega: sectores 45/45/45/45).

use engine::border_fold::{border_defects, BorderDefects};

/// El patrón de `nombre.fold` en `ORIGAMI_FOLD_DIR`, o `None` si no está.
fn carga(nombre: &str) -> Option<engine::cp::CreasePattern> {
    let dir = std::env::var_os("ORIGAMI_FOLD_DIR").map(std::path::PathBuf::from)?;
    let texto = std::fs::read_to_string(dir.join(format!("{nombre}.fold"))).ok()?;
    Some(formats::fold::from_fold(&texto).expect("FOLD válido").cp)
}

fn defectos(nombre: &str) -> Option<BorderDefects> {
    let cp = carga(nombre)?;
    let d = border_defects(&cp);
    eprintln!("BORDE {nombre}: {} abanicos, {} tiras: {d:?}", d.fans.len(), d.strips.len());
    Some(d)
}

#[test]
#[ignore = "corpus local: lee los FOLD de ORIGAMI_FOLD_DIR"]
fn genericman16_y_bookman_y_la_grulla_no_tienen_avisos_de_borde() {
    let mut vistos = 0;
    for nombre in ["genericman16", "bookman", "crane"] {
        match defectos(nombre) {
            Some(d) => {
                vistos += 1;
                assert!(d.fans.is_empty() && d.strips.is_empty(), "{nombre}: {d:?}");
            }
            None => eprintln!("OMITIDO: falta {nombre}.fold en ORIGAMI_FOLD_DIR"),
        }
    }
    if vistos == 0 {
        eprintln!("OMITIDO: ningún FOLD");
    }
}

#[test]
#[ignore = "corpus local: lee los FOLD de ORIGAMI_FOLD_DIR"]
fn hutao_tiene_cuatro_tiras_y_el_vertice_3_no_se_acusa() {
    let Some(d) = defectos("hutao") else {
        eprintln!("OMITIDO: falta hutao.fold en ORIGAMI_FOLD_DIR");
        return;
    };
    let mut pares: Vec<[usize; 2]> = d.strips.iter().map(|t| t.vertices).collect();
    pares.sort();
    assert_eq!(pares, vec![[1, 2], [4, 5], [1001, 1002], [1004, 1005]], "{d:?}");
    assert!(d.fans.iter().all(|f| f.vertex != 3), "el vértice 3 sí pliega: {d:?}");
    assert!(d.strips.iter().all(|t| !t.vertices.contains(&3)));
}
