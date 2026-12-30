//! Banco de pruebas del importador de imágenes (fase 1 de `docs/plan-importar-imagen.md`).
//!
//! Dibuja patrones cuya solución se conoce, los pasa por el importador y mide cuánto se parece
//! lo leído al original. Los patrones los genera el banco ([`banco::patrones`]); los de terceros
//! van FUERA del repositorio, en `ORIGAMI_IMG_DIR` (`nombre.png` junto a `nombre.cp`).
//!
//! ```text
//! cargo test -p formats --profile ci --test banco_imagenes_test -- --ignored --nocapture
//! ```

mod banco;

use banco::dibujo::{dibujar, Estilo};
use banco::medida::medir;
use banco::patrones::{plegar_hoja, Patron, Pliegue};
use formats::raster_import::{decode_png, parse_image, Image, RasterNote};
use std::time::Instant;

fn cruz() -> Patron {
    let linea = |kind, a, b| Pliegue { kind, a, b };
    use engine::cp::CreaseAssignment::{Mountain, Valley};
    Patron {
        lado: 4,
        pliegues: vec![
            linea(Mountain, (2.0, 0.0), (2.0, 2.0)),
            linea(Mountain, (2.0, 2.0), (2.0, 4.0)),
            linea(Mountain, (0.0, 2.0), (2.0, 2.0)),
            linea(Valley, (2.0, 2.0), (4.0, 2.0)),
        ],
    }
}

#[test]
fn medir_un_patron_contra_si_mismo_da_el_cien_por_cien() {
    let m = medir(&cruz(), &cruz());
    assert_eq!((m.hallados, m.sobrantes, m.color), (1.0, 0.0, 1.0));
    assert_eq!(m.nudos_mal, Some(0));
    assert_eq!(m.pliega, Some(true));
}

#[test]
fn medir_acusa_la_linea_que_falta_y_el_color_cambiado() {
    use engine::cp::CreaseAssignment::Valley;
    let mut leido = cruz();
    leido.pliegues.pop(); // falta 1 de 4 (longitudes iguales)
    leido.pliegues[0].kind = Valley; // 1 de los 3 hallados con el color cambiado
    let m = medir(&cruz(), &leido);
    assert!((m.hallados - 0.75).abs() < 0.03, "{m:?}");
    assert!((m.color - 2.0 / 3.0).abs() < 0.03, "{m:?}");
    assert_eq!(m.sobrantes, 0.0);
    assert_eq!(m.nudos_mal, Some(1));
    assert_eq!(m.pliega, Some(false));
}

#[test]
fn medir_acusa_la_linea_inventada() {
    let mut leido = cruz();
    let mut extra = leido.pliegues[0];
    (extra.a, extra.b) = ((1.0, 0.0), (1.0, 2.0));
    leido.pliegues.push(extra);
    let m = medir(&cruz(), &leido);
    assert!((m.sobrantes - 0.2).abs() < 0.03, "{m:?}");
}

#[test]
fn medir_cuenta_un_pliegue_colgante_sin_romperse() {
    let mut leido = cruz();
    let mut suelto = leido.pliegues[0];
    (suelto.a, suelto.b) = ((2.0, 2.0), (3.0, 3.0)); // acaba en mitad del papel
    leido.pliegues.push(suelto);
    let m = medir(&cruz(), &leido);
    assert!(m.nudos_mal > Some(0), "{m:?}");
    assert_eq!(m.pliega, Some(false));
}

#[test]
fn medir_no_cuenta_nudos_si_lo_leido_no_forma_un_patron() {
    let mut leido = cruz();
    let esquinas = [(0.5, 0.5), (1.5, 0.5), (1.5, 1.5), (0.5, 1.5)];
    for i in 0..4 {
        let mut lado = leido.pliegues[0];
        (lado.a, lado.b) = (esquinas[i], esquinas[(i + 1) % 4]); // una isla suelta
        leido.pliegues.push(lado);
    }
    let m = medir(&cruz(), &leido);
    assert_eq!((m.nudos_mal, m.pliega), (None, Some(false)), "{m:?}");
}

#[test]
fn los_patrones_generados_se_pliegan_y_son_repetibles() {
    for semilla in [1, 2, 3, 4] {
        let p = plegar_hoja(16, 10, semilla);
        assert!(p.pliegues.len() > 40, "semilla {semilla}: {} pliegues", p.pliegues.len());
        let m = medir(&p, &p);
        assert_eq!((m.nudos_mal, m.pliega), (Some(0), Some(true)), "semilla {semilla}");
        assert_eq!(p.pliegues, plegar_hoja(16, 10, semilla).pliegues);
    }
}

#[test]
fn un_dibujo_nitido_devuelve_la_referencia() {
    let p = plegar_hoja(16, 10, 1);
    let imagen = dibujar(&p, &Estilo::nitido(24.0));
    let out = parse_image(&imagen).expect("el importador lee un dibujo nítido");
    let m = medir(&p, &Patron::de_importado(&out.cp, p.lado));
    assert!(m.hallados > 0.995 && m.sobrantes < 0.005 && m.color > 0.995, "{m:?}");
    assert_eq!(m.pliega, Some(true), "{m:?}");
}

const CABECERA: &str = "| Patrón | Dibujo | Importador | Hallados | Sobran | Color bien | \
                        Nudos mal | ¿Pliega? | Tiempo |\n|---|---|---|---|---|---|---|---|---|";

/// Una fila de la tabla: lo que el importador actual saca de `imagen`.
fn fila(nombre: &str, dibujo: &str, referencia: &Patron, imagen: &Image) -> String {
    let inicio = Instant::now();
    let leido = parse_image(imagen);
    let tiempo = inicio.elapsed().as_secs_f64();
    let out = match leido {
        Ok(out) => out,
        Err(e) => {
            let motivo: String = e.to_string().split(['.', '(']).next().unwrap_or("").into();
            return format!(
                "| {nombre} | {dibujo} | rechazado: {motivo} | | | | | | {tiempo:.1} s |"
            );
        }
    };
    // ¿Avisa él mismo de que no lo entendió entero?
    let avisa = out.notes.iter().any(|n| matches!(n, RasterNote::PartlyRecognized { .. }));
    let como = if avisa { "lee y avisa" } else { "lee sin avisar" };
    let leido = Patron::de_importado(&out.cp, referencia.lado);
    // Un `.cp` de fuera puede venir con la `y` al revés: se mide en los dos sentidos.
    let m = [referencia.clone(), referencia.volteado()]
        .iter()
        .map(|r| medir(r, &leido))
        .max_by(|a, b| a.hallados.total_cmp(&b.hallados))
        .expect("dos sentidos");
    format!(
        "| {nombre} | {dibujo} | {como} | {:.1} % | {:.1} % | {:.1} % | {} | {} | {tiempo:.1} s |",
        100.0 * m.hallados,
        100.0 * m.sobrantes,
        100.0 * m.color,
        m.nudos_mal.map_or("sin medir".into(), |n| n.to_string()),
        match m.pliega {
            Some(true) => "sí",
            Some(false) => "no",
            None => "sin decidir",
        }
    )
}

#[test]
#[ignore = "medición: publica la tabla del importador"]
fn tabla_de_patrones_propios() {
    // Pasos no enteros, como en las imágenes reales: cada línea cae distinta sobre los píxeles.
    let jpeg = |px| Estilo { jpeg: Some(80), ..Estilo::apagado(px) };
    let estilos = [
        ("nítido, 24,3 px", Estilo::nitido(24.3)),
        ("nítido, 9,7 px", Estilo::nitido(9.7)),
        ("fino apagado, 24,3 px", Estilo::apagado(24.3)),
        ("fino apagado, 12,9 px", Estilo::apagado(12.9)),
        ("fino apagado, 9,7 px, JPEG 80", jpeg(9.7)),
        ("fino apagado, 6,4 px, JPEG 80", jpeg(6.4)),
    ];
    println!("{CABECERA}");
    for lado in [32, 40, 44, 52] {
        let p = plegar_hoja(lado, 12, u64::from(lado));
        let nombre = format!("rejilla {lado}, {} tramos", p.pliegues.len());
        for (dibujo, estilo) in &estilos {
            println!("{}", fila(&nombre, dibujo, &p, &dibujar(&p, estilo)));
        }
    }
}

/// Imágenes de terceros: `ORIGAMI_IMG_DIR/nombre@48.png` junto a `nombre@48.cp`, donde 48 son
/// las celdas de la rejilla. No se guardan en el repositorio.
#[test]
#[ignore = "necesita imágenes de terceros en ORIGAMI_IMG_DIR"]
fn tabla_de_imagenes_externas() {
    let dir = std::env::var_os("ORIGAMI_IMG_DIR").expect("define ORIGAMI_IMG_DIR");
    let mut imagenes: Vec<_> = std::fs::read_dir(dir)
        .expect("la carpeta existe")
        .map(|e| e.expect("entrada legible").path())
        .filter(|p| p.extension().is_some_and(|x| x == "png"))
        .collect();
    imagenes.sort();
    assert!(!imagenes.is_empty(), "no hay ningún .png en ORIGAMI_IMG_DIR");
    println!("{CABECERA}");
    for ruta in imagenes {
        let nombre = ruta.file_stem().expect("tiene nombre").to_string_lossy().into_owned();
        let lado: u32 = nombre
            .rsplit_once('@')
            .and_then(|(_, n)| n.parse().ok())
            .unwrap_or_else(|| panic!("{nombre}: el nombre debe acabar en @celdas"));
        let cp = std::fs::read_to_string(ruta.with_extension("cp")).expect("falta el .cp");
        let referencia = Patron::de_importado(&formats::cp::parse(&cp).cp, lado);
        let imagen = decode_png(&std::fs::read(&ruta).expect("legible")).expect("PNG válido");
        println!("{}", fila(&nombre, "externa", &referencia, &imagen));
    }
}
