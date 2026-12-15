//! 5.8 — el dragón de Lang importado con roles. `#[ignore]`: el PDF es de un tercero y no vive
//! en el repo (`ORIGAMI_FIXTURES` apunta a la carpeta con `dragon.pdf`).
//!
//! ```text
//! ORIGAMI_FIXTURES=<carpeta> cargo test -p formats --profile ci --test import_dragon_roles_test \
//!     -- --ignored --nocapture
//! ```
//!
//! La comparación con «el import previo» (el de `main` antes del cambio, sin roles) usa un
//! volcado `dragon_import_previo.json` (`{"cp": CreasePattern, "notas": ..}`) que se genera con
//! el código de antes del lote 5 y se guarda JUNTO al PDF, nunca en el repo. Sin ese archivo el
//! test comprueba solo los roles y lo dice.

use engine::assignment::role::CreaseRole;
use engine::cp::{CreaseAssignment, CreasePattern};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn fixtures() -> Option<PathBuf> {
    match std::env::var_os("ORIGAMI_FIXTURES") {
        Some(d) => Some(PathBuf::from(d)),
        None => {
            eprintln!("ORIGAMI_FIXTURES sin definir: se omite");
            None
        }
    }
}

#[test]
#[ignore = "necesita ORIGAMI_FIXTURES (dragon.pdf)"]
fn import_dragon_roles_y_coordenadas() {
    let Some(dir) = fixtures() else { return };
    let bytes = std::fs::read(dir.join("dragon.pdf")).expect("dragon.pdf en ORIGAMI_FIXTURES");
    let out = formats::pdf_import::parse_pdf(&bytes).expect("el dragon importa");

    // ---- Roles: cuántos trazos por rol. ----
    assert_eq!(out.roles.len(), out.cp.creases.len(), "un rol por pliegue");
    let mut por_rol: BTreeMap<String, usize> = BTreeMap::new();
    for r in &out.roles {
        *por_rol.entry(format!("{r:?}")).or_default() += 1;
    }
    eprintln!("roles del dragon: {por_rol:?} (total {})", out.roles.len());
    let n = |r: CreaseRole| out.roles.iter().filter(|x| **x == r).count();
    assert_eq!(n(CreaseRole::Free) + n(CreaseRole::MvReal), 0, "el dragon es estructural");
    assert!(n(CreaseRole::Contour { parity: 0 }) > 0 && n(CreaseRole::Contour { parity: 1 }) > 0);
    // Medido sobre este `dragon.pdf`: 75 + 68 contornos (verde y marron), 168 crestas, 108
    // bisagras y 2 referencias. NO hay borde: sus 6 trazos negros son una firma que la poda de
    // anotaciones quita (`PrunedAnnotation { count: 6 }`), y el papel se infiere de la caja.
    assert_eq!(n(CreaseRole::Contour { parity: 0 }), 75);
    assert_eq!(n(CreaseRole::Contour { parity: 1 }), 68);
    assert_eq!(n(CreaseRole::Ridge), 168);
    assert_eq!(n(CreaseRole::Hinge), 108);
    assert_eq!(n(CreaseRole::Border), 0, "el dragon no dibuja su contorno");
    assert!(out
        .notes
        .iter()
        .any(|n| matches!(n, formats::pdf_import::PdfNote::PrunedAnnotation { count: 6 })));
    assert_eq!(n(CreaseRole::Reference), 2, "los 2 tramos grises");
    // El rol y la asignación leída cuadran: borde <=> Border, gris <=> Reference/Flat.
    for (c, r) in out.cp.creases.iter().zip(&out.roles) {
        assert_eq!(c.assignment == CreaseAssignment::Border, *r == CreaseRole::Border);
        assert_eq!(c.assignment == CreaseAssignment::Flat, *r == CreaseRole::Reference);
    }
    // Todos los colores estructurales son pliegues M/V como marcador, y a la vez NINGUNO es un
    // monte/valle real: el documento los guardará `Unassigned` (lote 8).
    assert!(out.notes.iter().any(|n| matches!(
        n,
        formats::pdf_import::PdfNote::AssignmentNotMountainValley {
            degree_four: 196,
            maekawa_ok: 0
        }
    )));

    // ---- Coordenadas: iguales al import previo. ----
    let previo = dir.join("dragon_import_previo.json");
    let Ok(texto) = std::fs::read_to_string(&previo) else {
        eprintln!("sin {previo:?}: no se compara con el import previo");
        return;
    };
    let v: serde_json::Value = serde_json::from_str(&texto).expect("json previo");
    let antes: CreasePattern = serde_json::from_value(v["cp"].clone()).expect("cp previo");
    let n_antes = antes.vertices.len();
    assert!(out.cp.vertices.len() >= n_antes);
    let mut max_dif = 0.0f64;
    for (a, b) in antes.vertices.iter().zip(&out.cp.vertices) {
        max_dif = max_dif
            .max((a.position.x - b.position.x).abs())
            .max((a.position.y - b.position.y).abs());
    }
    let propios: Vec<_> =
        out.cp.creases.iter().filter(|c| c.assignment != CreaseAssignment::Flat).collect();
    assert_eq!(propios.len(), antes.creases.len(), "mismo numero de pliegues (sin los grises)");
    for (a, b) in antes.creases.iter().zip(&propios) {
        assert_eq!(
            (a.v0, a.v1, a.assignment),
            (b.v0, b.v1, b.assignment),
            "mismo pliegue y asignacion"
        );
    }
    eprintln!(
        "previo: {} vertices / {} pliegues; ahora: {} vertices ({} nuevos, de los grises) / {} pliegues propios + {} grises; \
         diferencia maxima de coordenada en los {} vertices del previo: {max_dif:e}",
        n_antes,
        antes.creases.len(),
        out.cp.vertices.len(),
        out.cp.vertices.len() - n_antes,
        propios.len(),
        out.cp.creases.len() - propios.len(),
        n_antes
    );
    assert_eq!(max_dif, 0.0, "coordenadas BIT A BIT iguales");
}
