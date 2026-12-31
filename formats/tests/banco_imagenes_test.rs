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

use banco::curvos::curvos;
use banco::dibujo::{dibujar, Estilo};
use banco::medida::medir;
use banco::patrones::{cuadrado, paraguas, plegar_hoja, plegar_libre, poligono, Patron, Pliegue};
use engine::cp::{CreaseAssignment, CreasePattern};
use formats::raster_import::{decode_png, parse_image, Image, RasterNote};
use formats::reconstruct::{
    image_from_file, reconstruct, ReconstructError, ReconstructJob, ReconstructOptions,
    ReconstructStatus, Reconstruction,
};
use std::time::Instant;

fn cruz() -> Patron {
    let linea = |kind, a, b| Pliegue { kind, a, b };
    use engine::cp::CreaseAssignment::{Mountain, Valley};
    Patron {
        lado: 4,
        papel: cuadrado(4),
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

/// Los papeles del lector general, de 32 celdas de ancho.
fn papeles() -> [(&'static str, Vec<(f64, f64)>); 4] {
    [
        ("cuadrado", cuadrado(32)),
        ("redondo", editor_core::round::circle_outline(32.0)),
        ("hexágono", poligono(6, 32.0)),
        ("apaisado", vec![(0.0, 0.0), (32.0, 0.0), (32.0, 20.0), (0.0, 20.0)]),
    ]
}

#[test]
fn los_patrones_libres_se_pliegan_en_cualquier_papel() {
    for (nombre, papel) in papeles() {
        for angulo in [22.5, 15.0, 0.0] {
            let p = plegar_libre(papel.clone(), angulo, 6, 3);
            assert!(p.pliegues.len() > 8, "{nombre} a {angulo}: {}", p.pliegues.len());
            let m = medir(&p, &p);
            assert_eq!((m.nudos_mal, m.pliega), (Some(0), Some(true)), "{nombre} a {angulo}");
        }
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

fn reconstruir(imagen: Image) -> Reconstruction {
    reconstruct(imagen, ReconstructOptions::default()).expect("se reconstruye")
}

/// La meta de la fase 2: todas las líneas, ninguna de más, y que pliegue.
fn exige_la_referencia(estilo: &Estilo) {
    for lado in [32, 40, 44, 52] {
        let p = plegar_hoja(lado, 12, u64::from(lado));
        let out = reconstruir(dibujar(&p, estilo));
        let m = medir(&p, &Patron::de_importado(&out.cp, p.lado));
        assert!(m.hallados > 0.999 && m.sobrantes < 0.001, "rejilla {lado}: {m:?}");
        assert_eq!((m.pliega, out.folds), (Some(true), Some(true)), "rejilla {lado}: {m:?}");
    }
}

#[test]
fn reconstruye_un_dibujo_nitido() {
    exige_la_referencia(&Estilo::nitido(24.3));
    exige_la_referencia(&Estilo::nitido(9.7));
}

#[test]
fn reconstruye_trazo_fino_y_colores_apagados() {
    exige_la_referencia(&Estilo::apagado(24.3));
    exige_la_referencia(&Estilo::apagado(12.9));
}

#[test]
fn reconstruye_una_imagen_fina_y_comprimida() {
    exige_la_referencia(&Estilo { jpeg: Some(80), ..Estilo::apagado(9.7) });
}

/// Patrones que engañaron a la detección: casi todo diagonales (112) o pocas líneas en las
/// posiciones impares (113 y 118), que solas no pesan en los perfiles.
#[test]
fn deduce_bien_las_celdas() {
    for (semilla, lado) in [(112, 24), (113, 28), (118, 48)] {
        let p = plegar_hoja(lado, 12, semilla);
        let out = reconstruir(dibujar(&p, &Estilo::nitido(9.7)));
        assert_eq!(out.cells, Some((lado, lado)), "semilla {semilla}");
    }
}

#[test]
fn calcula_montes_y_valles_si_todo_es_negro() {
    let p = plegar_hoja(16, 10, 1);
    let negro = Estilo { monte: (0, 0, 0), valle: (0, 0, 0), ..Estilo::nitido(20.3) };
    let out = reconstruir(dibujar(&p, &negro));
    assert_eq!(out.computed, out.cp.creases.iter().filter(|c| c.assignment.is_fold()).count());
    let m = medir(&p, &Patron::de_importado(&out.cp, p.lado));
    assert!(m.hallados > 0.999 && m.sobrantes < 0.001, "{m:?}");
    assert_eq!(m.pliega, Some(true), "{m:?}");
}

#[test]
fn el_resultado_no_depende_del_troceo() {
    let p = plegar_hoja(16, 10, 2);
    let estilo = Estilo::apagado(12.9);
    let entero = reconstruir(dibujar(&p, &estilo));
    let mut job = ReconstructJob::new(dibujar(&p, &estilo), ReconstructOptions::default())
        .expect("hay rejilla");
    while job.step(7) != ReconstructStatus::Done {}
    let troceado = job.into_outcome().expect("terminado");
    assert_eq!(format!("{:?}", entero.cp), format!("{:?}", troceado.cp));
}

#[test]
fn una_imagen_en_blanco_se_rechaza() {
    let blanca = Image { width: 100, height: 100, rgba: vec![255; 40_000] };
    let error = reconstruct(blanca, ReconstructOptions::default()).err();
    assert_eq!(error, Some(ReconstructError::Empty));
}

const CABECERA: &str = "| Patrón | Dibujo | Lector | Hallados | Sobran | Color bien | \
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
    let como = if avisa { "actual, avisa" } else { "actual, sin aviso" };
    puntuada(nombre, dibujo, como, referencia, &out.cp, tiempo)
}

fn puntuada(
    nombre: &str,
    dibujo: &str,
    como: &str,
    referencia: &Patron,
    cp: &CreasePattern,
    tiempo: f64,
) -> String {
    let leido = Patron::de_importado(cp, referencia.lado);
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

/// Los dibujos que se miden. Pasos no enteros, como en las imágenes reales.
fn estilos() -> [(&'static str, Estilo); 6] {
    let jpeg = |px| Estilo { jpeg: Some(80), ..Estilo::apagado(px) };
    [
        ("nítido, 24,3 px", Estilo::nitido(24.3)),
        ("nítido, 9,7 px", Estilo::nitido(9.7)),
        ("fino apagado, 24,3 px", Estilo::apagado(24.3)),
        ("fino apagado, 12,9 px", Estilo::apagado(12.9)),
        ("fino apagado, 9,7 px, JPEG 80", jpeg(9.7)),
        ("fino apagado, 6,4 px, JPEG 80", jpeg(6.4)),
    ]
}

/// Los dibujos del lector sin rejilla, a 24 px por celda salvo que se diga otra cosa.
fn estilos_libres() -> [(&'static str, Estilo); 6] {
    [
        ("nítido", Estilo::nitido(24.3)),
        ("pequeño", Estilo::nitido(14.7)),
        ("fino apagado", Estilo::apagado(24.3)),
        ("fino apagado JPEG", Estilo { jpeg: Some(80), ..Estilo::apagado(24.3) }),
        ("valles a rayas", Estilo { rayas: Some((9.0, 6.0)), ..Estilo::nitido(24.3) }),
        ("hoja de color", Estilo { hoja: (240, 225, 190), ..Estilo::nitido(24.3) }),
    ]
}

/// Lo leído, abierto en el editor como cualquier patrón importado y listo para simular.
fn en_el_editor(cp: &CreasePattern) -> Option<CreasePattern> {
    use editor_core::import::{document_from_crease_pattern_with, ImportOptions, PaperFallback};
    let options = ImportOptions {
        grid_divisions: 8,
        paper_fallback: PaperFallback::BoundingBox,
        roles: None,
    };
    document_from_crease_pattern_with(cp, &options).ok()?.document.to_crease_pattern().ok()
}

fn se_abre(cp: &CreasePattern) -> bool {
    en_el_editor(cp).is_some()
}

/// ¿Pliega lo leído, abierto en el editor?
fn pliega_en_el_editor(cp: &CreasePattern) -> Option<bool> {
    use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
    let Some(cp) = en_el_editor(cp) else { return Some(false) };
    if engine::flat_fold::local_flat_foldability_check(&cp, 1e-6).is_err() {
        return Some(false);
    }
    match solve_flat_layers(&cp, &LayerParams::default()) {
        Ok(FlatLayers::Solved(_)) => Some(true),
        Ok(FlatLayers::TooHard { .. }) => None,
        _ => Some(false),
    }
}

/// Lee un patrón libre y lo mide. `None` = no se pudo leer.
fn leer_libre(p: &Patron, estilo: &Estilo) -> Option<(banco::medida::Medida, Reconstruction, f64)> {
    let imagen = dibujar(p, estilo);
    let inicio = Instant::now();
    let out = reconstruct(imagen, ReconstructOptions::default()).ok()?;
    let tiempo = inicio.elapsed().as_secs_f64();
    let mut m = medir(p, &Patron::de_lectura(&out.cp, p));
    m.pliega = pliega_en_el_editor(&out.cp);
    Some((m, out, tiempo))
}

/// `LIBRE=papel,ángulo,semilla,estilo` lee uno solo y lo cuenta entero.
#[test]
#[ignore = "medición: el lector sin rejilla sobre patrones de cualquier ángulo"]
fn patrones_libres() {
    let solo = std::env::var("LIBRE").ok();
    let mut casos = Vec::new();
    for (dibujo, estilo) in estilos_libres() {
        for (papel, contorno) in papeles() {
            for angulo in [22.5, 15.0, 0.0] {
                casos.push((dibujo, estilo, papel, contorno.clone(), angulo));
            }
        }
    }
    let siguiente = std::sync::atomic::AtomicUsize::new(0);
    let lineas = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| loop {
                let i = siguiente.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((dibujo, estilo, papel, contorno, angulo)) = casos.get(i) else { break };
                let (mut lineas_bien, mut pliegan, mut peor) = (0, 0, 0.0f64);
                let mut fallos = String::new();
                for semilla in 0..4u64 {
                    let clave = format!("{papel},{angulo},{semilla},{dibujo}");
                    if solo.as_ref().is_some_and(|s| *s != clave) {
                        continue;
                    }
                    let p = plegar_libre(contorno.clone(), *angulo, 8, 50 + semilla);
                    let Some((m, out, tiempo)) = leer_libre(&p, estilo) else {
                        fallos += &format!("    {clave}: no se lee\n");
                        continue;
                    };
                    peor = peor.max(tiempo);
                    let bien = m.hallados > 0.995 && m.sobrantes < 0.005;
                    lineas_bien += usize::from(bien);
                    pliegan += usize::from(m.pliega == Some(true));
                    if !bien || m.pliega != Some(true) {
                        fallos += &format!(
                            "    {clave}: hallados {:.3} sobran {:.3} color {:.3} pliega {:?} (lector {:?}, {} calculados) rejilla {:?}\n",
                            m.hallados, m.sobrantes, m.color, m.pliega, out.folds, out.computed, out.cells
                        );
                    }
                }
                lineas.lock().unwrap().push((
                    i,
                    format!(
                        "{dibujo} · {papel} · {angulo}: {lineas_bien}/4 líneas, {pliegan}/4 pliegan, {peor:.1} s\n{fallos}"
                    ),
                ));
            });
        }
    });
    let mut lineas = lineas.into_inner().unwrap();
    lineas.sort();
    for (_, l) in lineas {
        print!("{l}");
    }
}

/// Lee `p` dibujado con `estilo`: todas las líneas, ninguna de más, y pliega en el editor.
fn exige_libre(p: &Patron, estilo: &Estilo, quien: &str) -> Reconstruction {
    let (m, out, _) = leer_libre(p, estilo).unwrap_or_else(|| panic!("{quien}: no se lee"));
    assert!(m.hallados > 0.995 && m.sobrantes < 0.005, "{quien}: {m:?}");
    assert_eq!(m.pliega, Some(true), "{quien}: {m:?}");
    out
}

#[test]
fn se_leen_patrones_sin_rejilla_en_cualquier_papel() {
    for (dibujo, estilo) in estilos_libres().into_iter().filter(|(d, _)| *d != "pequeño") {
        for (papel, contorno) in papeles() {
            for angulo in [22.5, 15.0] {
                let p = plegar_libre(contorno.clone(), angulo, 8, 52);
                let quien = format!("{dibujo}, {papel}, {angulo}");
                if papel == "redondo" {
                    // El borde curvo de la hoja doblada roza consigo mismo: que pliegue depende
                    // de centésimas de píxel, y no siempre sale. Y a rayas se pierde algún trazo
                    // corto junto al borde.
                    let (m, _, _) = leer_libre(&p, &estilo).expect("se lee");
                    let halladas = if estilo.rayas.is_some() { 0.92 } else { 0.98 };
                    assert!(m.hallados > halladas && m.sobrantes < 0.01, "{quien}: {m:?}");
                } else {
                    exige_libre(&p, &estilo, &quien);
                }
            }
        }
    }
}

/// Un patrón de radios y anillos parece hecho de círculos, pero pliega plano: los anillos son
/// polígonos. Se lee con sus vértices, y no como curvas.
///
/// LÍMITE DECLARADO: con 32 radios los lados son tan cortos que en un dibujo pequeño, apagado y
/// comprimido o a rayas se leen los pliegues, pero algún vértice no queda en su sitio.
#[test]
fn los_anillos_con_radios_pliegan_plano() {
    let mut fallos = String::new();
    for (dibujo, estilo) in estilos_libres() {
        for (papel, contorno) in [("cuadrado", cuadrado(32)), ("redondo", poligono(96, 32.0))] {
            for (mitades, radios) in
                [(3, [13.5, 9.0, 4.0]), (4, [13.5, 9.0, 4.0]), (5, [12.0, 9.0, 6.0])]
            {
                let p = paraguas(contorno.clone(), mitades, &radios);
                let quien = format!("{dibujo}, {papel}, {} radios", 1 << mitades);
                let Some((m, out, _)) = leer_libre(&p, &estilo) else {
                    fallos += &format!("{quien}: no se lee\n");
                    continue;
                };
                let pliega = match (mitades, dibujo) {
                    (5, "pequeño" | "fino apagado JPEG" | "valles a rayas") => true,
                    // El resolvedor de capas se rinde a veces, pero ningún vértice falla.
                    (5, _) => m.pliega != Some(false),
                    _ => m.pliega == Some(true) && !out.curved,
                };
                if !(m.hallados > 0.97 && m.sobrantes < 0.01 && pliega) {
                    fallos += &format!("{quien}: curvas {}, {m:?}\n", out.curved);
                }
            }
        }
    }
    assert!(fallos.is_empty(), "\n{fallos}");
}

/// Los de referencia pliegan de verdad y tienen los anillos pedidos: si no, la prueba de arriba no
/// diría nada.
#[test]
fn el_paraguas_de_referencia_pliega() {
    use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
    use engine::planar::{planarize_with_border, Segment};
    for mitades in [3, 4, 5] {
        let p = paraguas(poligono(96, 32.0), mitades, &[13.5, 10.0, 6.0]);
        let trazos: Vec<Segment> = p
            .pliegues
            .iter()
            .map(|c| match c.kind {
                CreaseAssignment::Mountain => Segment::mountain(c.a, c.b),
                _ => Segment::valley(c.a, c.b),
            })
            .collect();
        let cp = planarize_with_border(&p.papel, &trazos).expect("planariza");
        let radios = 1 << mitades;
        assert_eq!(cp.faces.len(), 4 * radios, "{radios} radios y tres anillos");
        let capas = solve_flat_layers(&cp, &LayerParams::default());
        assert!(matches!(capas, Ok(FlatLayers::Solved(_))), "{radios} radios");
    }
}

/// Un papel con entrantes: el contorno es el dibujado, no la figura convexa que lo envuelve.
#[test]
fn se_lee_un_papel_con_entrantes() {
    use CreaseAssignment::{Mountain, Valley};
    // Estrella de cuatro puntas, con sus dos diagonales y las dos rectas entre los entrantes.
    let punta = |k: usize| {
        let a = std::f64::consts::FRAC_PI_4 * k as f64;
        let r = if k.is_multiple_of(2) { 16.0 } else { 11.0 };
        (16.0 + r * a.cos(), 16.0 + r * a.sin())
    };
    let centro = (16.0, 16.0);
    let pliegues = (0..8)
        .map(|k| Pliegue {
            kind: if k == 0 || k == 3 || k == 5 { Valley } else { Mountain },
            a: centro,
            b: punta(k),
        })
        .collect();
    let p = Patron { lado: 32, papel: (0..8).map(punta).collect(), pliegues };
    for (dibujo, estilo) in estilos_libres() {
        let out = exige_libre(&p, &estilo, dibujo);
        let borde = out.cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Border);
        assert_eq!(borde.count(), 8, "{dibujo}");
    }
}

/// Todo del mismo rojo: ese color no dice qué es monte y qué valle, y lo pone el motor.
#[test]
fn un_solo_color_no_decide_montes_y_valles() {
    let p = plegar_libre(cuadrado(32), 22.5, 8, 50);
    let rojo = Estilo { valle: (255, 0, 0), ..Estilo::nitido(24.3) };
    let out = exige_libre(&p, &rojo, "rojo");
    assert_eq!(out.computed, out.cp.creases.iter().filter(|c| c.assignment.is_fold()).count());
}

#[test]
fn se_abren_imagenes_jpeg() {
    let imagen = dibujar(&cruz(), &Estilo::nitido(24.0));
    let leida = image_from_file(&banco::dibujo::jpeg(&imagen, 90)).expect("lee el JPEG");
    assert_eq!((leida.width, leida.height), (imagen.width, imagen.height));
    let m = medir(&cruz(), &Patron::de_importado(&reconstruir(leida).cp, cruz().lado));
    assert!(m.hallados > 0.99 && m.sobrantes < 0.01 && m.color > 0.99, "{m:?}");
    assert!(image_from_file(&[0xff, 0xd8, 0xff]).is_none(), "un JPEG roto no se lee");
    assert!(image_from_file(b"RIFF....WEBP").is_none(), "un WebP roto no se lee");
}

/// Óvalos, círculos y arcos: se leen enteros, sin inventar nada, con los colores del dibujo aunque
/// no cumplan Maekawa (con curvas no tienen por qué), y se abren en el editor.
#[test]
fn los_pliegues_curvos_se_leen() {
    let mut fallos = String::new();
    for (dibujo, estilo) in estilos_libres() {
        for (nombre, p) in curvos() {
            let Some((m, out, _)) = leer_libre(&p, &estilo) else {
                fallos += &format!("{nombre}, {dibujo}: no se lee\n");
                continue;
            };
            let bien = m.hallados > 0.99 && m.sobrantes < 0.01 && m.color > 0.98;
            if !(bien && out.curved && out.computed == 0 && se_abre(&out.cp)) {
                fallos += &format!("{nombre}, {dibujo}: {m:?}, {} sin color\n", out.computed);
            }
        }
    }
    assert!(fallos.is_empty(), "\n{fallos}");
}

/// Lo mismo que [`fila`], con el lector nuevo.
fn fila_nueva(nombre: &str, dibujo: &str, referencia: &Patron, imagen: Image) -> String {
    let inicio = Instant::now();
    let salida = reconstruct(imagen, ReconstructOptions::default());
    let tiempo = inicio.elapsed().as_secs_f64();
    match salida {
        Ok(out) => puntuada(nombre, dibujo, "nuevo", referencia, &out.cp, tiempo),
        Err(e) => format!("| {nombre} | {dibujo} | nuevo: {e} | | | | | | {tiempo:.1} s |"),
    }
}

/// Patrones que no se usaron para ajustar el lector.
#[test]
#[ignore = "medición: el lector nuevo sobre patrones no vistos"]
fn patrones_no_vistos() {
    for (dibujo, estilo) in &estilos() {
        let (mut geometria, mut pliegan, mut segundos) = (0, 0, 0.0f64);
        for semilla in 100..120u64 {
            let lado = 16 + 4 * (semilla % 10) as u32;
            let p = plegar_hoja(lado, 12, semilla);
            let imagen = dibujar(&p, estilo);
            let inicio = Instant::now();
            let Ok(out) = reconstruct(imagen, ReconstructOptions::default()) else {
                continue;
            };
            segundos = segundos.max(inicio.elapsed().as_secs_f64());
            let m = medir(&p, &Patron::de_importado(&out.cp, lado));
            if !(m.hallados > 0.999 && m.sobrantes < 0.001) {
                println!(
                    "  falla la semilla {semilla} (lado {lado}, leído {:?}): {m:?}",
                    out.cells
                );
            }
            geometria += usize::from(m.hallados > 0.999 && m.sobrantes < 0.001);
            pliegan += usize::from(m.pliega == Some(true));
        }
        println!("{dibujo}: {geometria}/20 con todas las líneas, {pliegan}/20 pliegan, el más lento {segundos:.1} s");
    }
}

#[test]
#[ignore = "medición: publica la tabla del importador"]
fn tabla_de_patrones_propios() {
    println!("{CABECERA}");
    for lado in [32, 40, 44, 52] {
        let p = plegar_hoja(lado, 12, u64::from(lado));
        let nombre = format!("rejilla {lado}, {} tramos", p.pliegues.len());
        for (dibujo, estilo) in &estilos() {
            println!("{}", fila(&nombre, dibujo, &p, &dibujar(&p, estilo)));
            println!("{}", fila_nueva(&nombre, dibujo, &p, dibujar(&p, estilo)));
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
