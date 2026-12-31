//! El kit de QA manual: archivos de muestra, propios, y lo que tiene que salir con cada uno.
//!
//! La prueba normal los importa como la app y comprueba lo esperado. Para probarlos a mano:
//!
//! ```text
//! KIT_QA=/ruta/a/una/carpeta cargo test -p formats --profile ci --test kit_qa_test -- --ignored
//! ```
//!
//! La lista para seguirlos en la app está en `docs/qa-importacion.md`.

#[allow(dead_code)]
mod banco;

use banco::curvos::curvos;
use banco::dibujo::{dibujar, jpeg, Estilo};
use banco::patrones::{cuadrado, paraguas, plegar_hoja, plegar_libre, poligono, Patron, Pliegue};
use editor_core::document::EditorDocument;
use editor_core::import::{document_from_crease_pattern_with, ImportOptions, PaperFallback};
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::flat_fold::local_flat_foldability_check;
use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
use engine::planar::{planarize_with_border, Segment};
use formats::reconstruct::{image_from_file, reconstruct, ReconstructOptions};
use formats::registry::{ImportOutcome, Scope, REGISTRY};
use std::f64::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Sale {
    /// Pliega plano.
    Plano,
    /// Tiene pliegues curvos: se simula, y plano no queda.
    Curvo,
}

struct Muestra {
    archivo: &'static str,
    bytes: Vec<u8>,
    sale: Sale,
}

fn png(p: &Patron, estilo: &Estilo) -> Vec<u8> {
    let imagen = dibujar(p, estilo);
    let mut bytes = Vec::new();
    let mut png = png::Encoder::new(&mut bytes, imagen.width as u32, imagen.height as u32);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    let mut datos = png.write_header().expect("cabecera");
    datos.write_image_data(&imagen.rgba).expect("codifica a PNG");
    datos.finish().expect("cierra el PNG");
    bytes
}

fn cp(p: &Patron) -> CreasePattern {
    let trazos: Vec<Segment> = p
        .pliegues
        .iter()
        .map(|c| match c.kind {
            CreaseAssignment::Mountain => Segment::mountain(c.a, c.b),
            _ => Segment::valley(c.a, c.b),
        })
        .collect();
    planarize_with_border(&p.papel, &trazos).expect("planariza")
}

/// Monte o valle de cada uno de ocho radios en el centro: 5 y 3, que es lo que pide Maekawa.
const RADIOS: [bool; 8] = [true, false, true, false, true, true, false, true];

/// Hoja redonda con un círculo monte y otro valle, y ocho radios que cambian de color en cada uno.
fn curvas_svg() -> Vec<u8> {
    let mut s = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-2 -2 404 404" fill="none" stroke-width="2">
<circle cx="200" cy="200" r="200" stroke="#000000"/>
<circle cx="200" cy="200" r="140" stroke="#ff0000"/>
<path d="M280 200a80 80 0 1 1-160 0a80 80 0 1 1 160 0z" stroke="#0000ff"/>
"##,
    );
    for (k, monte) in RADIOS.into_iter().enumerate() {
        let (y, x) = (TAU * k as f64 / 8.0).sin_cos();
        let mut monte = monte;
        for (a, b) in [(0.0, 80.0), (80.0, 140.0), (140.0, 200.0)] {
            let color = if monte { "#ff0000" } else { "#0000ff" };
            s += &format!(
                "<line x1=\"{:.6}\" y1=\"{:.6}\" x2=\"{:.6}\" y2=\"{:.6}\" stroke=\"{color}\"/>\n",
                200.0 + a * x,
                200.0 + a * y,
                200.0 + b * x,
                200.0 + b * y
            );
            monte = !monte;
        }
    }
    (s + "</svg>\n").into_bytes()
}

/// Hoja cuadrada con un círculo y los mismos ocho radios.
fn circulo_y_radios() -> Patron {
    let punto = |r: f64, a: f64| (16.0 + r * a.cos(), 16.0 + r * a.sin());
    let color =
        |monte: bool| if monte { CreaseAssignment::Mountain } else { CreaseAssignment::Valley };
    let circulo = (0..96).map(|k| Pliegue {
        kind: CreaseAssignment::Mountain,
        a: punto(8.0, TAU * k as f64 / 96.0),
        b: punto(8.0, TAU * (k + 1) as f64 / 96.0),
    });
    let radios = RADIOS.into_iter().enumerate().flat_map(|(k, monte)| {
        let a = TAU * k as f64 / 8.0;
        let borde = 16.0 / a.cos().abs().max(a.sin().abs());
        [(0.0, 8.0, monte), (8.0, borde, !monte)].map(|(r, s, m)| Pliegue {
            kind: color(m),
            a: punto(r, a),
            b: punto(s, a),
        })
    });
    Patron { lado: 32, papel: cuadrado(32), pliegues: circulo.chain(radios).collect() }
}

/// Hoja apaisada con dos arcos de lado a lado, como PDF.
fn curvas_pdf() -> Vec<u8> {
    let dibujo = "2 w 0 0 0 RG 50 50 500 300 re S\n\
                  1 0 0 RG 50 120 m 200 260 400 260 550 120 c S\n\
                  0 0 1 RG 50 220 m 200 360 400 360 550 220 c S\n";
    let objetos = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 400] /Contents 4 0 R >>".to_string(),
        format!("<< /Length {} >>\nstream\n{dibujo}\nendstream", dibujo.len() + 1),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut sitios = Vec::new();
    for (i, o) in objetos.iter().enumerate() {
        sitios.push(pdf.len());
        pdf += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
    }
    let tabla = pdf.len();
    pdf += "xref\n0 5\n0000000000 65535 f \n";
    for s in sitios {
        pdf += &format!("{s:010} 00000 n \n");
    }
    pdf += &format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{tabla}\n%%EOF\n");
    pdf.into_bytes()
}

fn kit() -> Vec<Muestra> {
    use Sale::{Curvo, Plano};
    let apaisada = vec![(0.0, 0.0), (32.0, 0.0), (32.0, 20.0), (0.0, 20.0)];
    let redonda = || poligono(96, 32.0);
    let nitido = Estilo::nitido(24.3);
    let rayas = Estilo { rayas: Some((9.0, 6.0)), ..nitido };
    let curvo =
        |nombre: &str| curvos().into_iter().find(|c| c.0 == nombre).expect("está en el banco").1;
    let anillos = paraguas(redonda(), 4, &[13.5, 9.0, 4.0]);
    let angulos = plegar_libre(cuadrado(32), 22.5, 8, 50);
    let muestra = |archivo, bytes, sale| Muestra { archivo, bytes, sale };
    vec![
        muestra("01-rejilla.png", png(&plegar_hoja(16, 8, 3), &nitido), Plano),
        muestra("02-angulos-22-5.png", png(&angulos, &nitido), Plano),
        muestra("03-valles-a-rayas.png", png(&angulos, &rayas), Plano),
        muestra(
            "04-rectangular.jpg",
            jpeg(&dibujar(&plegar_libre(apaisada, 22.5, 8, 51), &Estilo::apagado(24.3)), 80),
            Plano,
        ),
        muestra("05-papel-redondo.png", png(&plegar_libre(redonda(), 15.0, 8, 52), &nitido), Plano),
        muestra("06-anillos-y-radios.png", png(&anillos, &nitido), Plano),
        muestra("07-ovalos-concentricos.png", png(&curvo("óvalos concéntricos"), &nitido), Curvo),
        muestra("08-circulo-y-radios.png", png(&circulo_y_radios(), &nitido), Curvo),
        muestra("09-anillos-y-radios.cp", formats::cp::to_cp(&cp(&anillos)).into_bytes(), Plano),
        muestra("10-anillos-y-radios.fold", formats::fold::to_fold(&cp(&anillos)).into(), Plano),
        muestra("11-curvas.svg", curvas_svg(), Curvo),
        muestra("12-curvas.pdf", curvas_pdf(), Curvo),
        muestra(
            "13-angulos-22-5.svg",
            formats::svg::to_svg(&documento(&cp(&angulos))).into(),
            Plano,
        ),
    ]
}

fn documento(cp: &CreasePattern) -> EditorDocument {
    let options = ImportOptions {
        grid_divisions: 8,
        paper_fallback: PaperFallback::BoundingBox,
        roles: None,
    };
    document_from_crease_pattern_with(cp, &options).expect("se abre").document
}

const DIRECTA: &str = "se abre directamente";

/// Como la app: el importador del formato y, si es una imagen que no puede leer, «Reconstruir».
fn importa(m: &Muestra) -> (CreasePattern, &'static str) {
    if let Ok(ImportOutcome::Pattern(p)) =
        REGISTRY.import(&m.bytes, Some(m.archivo), Scope::Pattern)
    {
        return (p.cp, DIRECTA);
    }
    let imagen = image_from_file(&m.bytes).unwrap_or_else(|| panic!("{}: no se lee", m.archivo));
    let out = reconstruct(imagen, ReconstructOptions::default())
        .unwrap_or_else(|e| panic!("{}: {e}", m.archivo));
    (out.cp, "Reconstruir")
}

/// GARANTIZA que cada archivo del kit entra, se abre en el editor y da lo que promete.
#[test]
fn cada_muestra_da_lo_que_promete() {
    for m in kit() {
        let (leido, como) = importa(&m);
        let imagen = m.archivo.ends_with("png") || m.archivo.ends_with("jpg");
        // De las imágenes, solo la de rejilla se lee sin reconstruir.
        let directa = !imagen || m.archivo.starts_with("01");
        assert_eq!(como == DIRECTA, directa, "{}: {como}", m.archivo);
        let cp = documento(&leido)
            .to_crease_pattern()
            .unwrap_or_else(|e| panic!("{}: el motor no lo acepta: {e:?}", m.archivo));
        let curvo = engine::curves::curve_points(&cp).contains(&true);
        println!("{} | {como} | {} caras | {:?}", m.archivo, cp.faces.len(), m.sale);
        match m.sale {
            Sale::Curvo => {
                assert!(curvo, "{}: sin curvas", m.archivo);
                // Lo único que le impide plegar plano es la curva.
                let curva = engine::curves::curve_points(&cp);
                if let Err(fallos) = local_flat_foldability_check(&cp, 1e-6) {
                    let otros: Vec<_> = fallos.iter().filter(|f| !curva[f.vertex]).collect();
                    assert!(otros.is_empty(), "{}: {otros:?}", m.archivo);
                }
            }
            Sale::Plano => {
                assert!(!curvo, "{}: se leyó como curvo", m.archivo);
                let capas = solve_flat_layers(&cp, &LayerParams::default());
                assert!(matches!(capas, Ok(FlatLayers::Solved(_))), "{}: no pliega", m.archivo);
            }
        }
    }
}

#[test]
#[ignore = "escribe el kit en la carpeta KIT_QA"]
fn escribe_el_kit() {
    let carpeta = std::env::var("KIT_QA").expect("KIT_QA dice en qué carpeta");
    std::fs::create_dir_all(&carpeta).expect("crea la carpeta");
    for m in kit() {
        std::fs::write(std::path::Path::new(&carpeta).join(m.archivo), &m.bytes).expect("escribe");
    }
}

/// GARANTIZA que un dibujo sin rejilla no se abre con una rejilla inventada de celdas de unos
/// pocos píxeles: se rechaza, y al reconstruirlo sale entero.
#[test]
fn un_miura_no_se_abre_con_una_rejilla_inventada() {
    let doc = editor_core::generators::miura(4, 3, 1.0, 1.0, 0.5).expect("genera");
    let bytes = formats::raster::to_png(&doc, &Default::default()).expect("PNG");
    let (leido, como) = importa(&Muestra { archivo: "miura.png", bytes, sale: Sale::Plano });
    assert_eq!(como, "Reconstruir");
    let caras = |d: &EditorDocument| d.to_crease_pattern().expect("planariza").faces.len();
    assert_eq!(caras(&documento(&leido)), caras(&doc));
}
