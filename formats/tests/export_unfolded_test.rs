//! Lote 7 — exportar los tramos «sin plegar» (FOLD, `.cp`, SVG, PDF) y lo que pasa al volver a
//! importarlos. «Sin plegar» vive en `StrokeInfo.fold` del documento; al exportar solo se ve
//! como `Flat` (FOLD/`.cp`, vía `to_crease_pattern`) o como trazo auxiliar (SVG/PDF/PNG).

use editor_core::document::{EditorDocument, ElementId, FoldState, StrokeInfo};
use engine::cp::CreaseAssignment;
use engine::planar::SegmentAssignment as S;

/// Papel de 2: vertical montaña (x=0.5), horizontal valle (y=1) y diagonal valle. La
/// horizontal es la que se marca «sin plegar» (3 tramos tras planarizar al cruzar las otras).
fn documento(sin_plegar: bool) -> (EditorDocument, ElementId) {
    let mut d = EditorDocument::new(2.0, 8).unwrap();
    d.add_crease((0.5, 0.0), (0.5, 2.0), S::Mountain).unwrap().unwrap();
    let h = d.add_crease((0.0, 1.0), (2.0, 1.0), S::Valley).unwrap().unwrap();
    d.add_crease((0.0, 0.0), (2.0, 2.0), S::Valley).unwrap().unwrap();
    if sin_plegar {
        d.set_stroke_info(h, StrokeInfo { fold: FoldState::Unfolded, ..StrokeInfo::default() })
            .unwrap();
    }
    (d, h)
}

fn cuenta(cp: &engine::cp::CreasePattern, a: CreaseAssignment) -> usize {
    cp.creases.iter().filter(|c| c.assignment == a).count()
}

/// 7.1: los tramos «sin plegar» salen con `F` en `edges_assignment`; los demás conservan M/V/B.
#[test]
fn fold_exporta_unfolded_como_f() {
    let (d, _) = documento(true);
    let cp = d.to_crease_pattern().unwrap();
    let fold = formats::fold::to_fold(&cp);
    let v: serde_json::Value = serde_json::from_str(&fold).unwrap();
    let asig: Vec<&str> =
        v["edges_assignment"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    let n = |l: &str| asig.iter().filter(|a| **a == l).count();
    assert_eq!(n("F"), 3, "la horizontal sin plegar (3 tramos) sale `F`: {asig:?}");
    assert_eq!(n("M"), 3, "la vertical sigue montaña");
    assert_eq!(n("V"), 3, "la diagonal sigue valle");
    // Y sin trazos «sin plegar» no sale ni una `F`.
    let (d0, _) = documento(false);
    let f0 = formats::fold::to_fold(&d0.to_crease_pattern().unwrap());
    assert!(!f0.contains("\"F\""), "sin «sin plegar» no hay `F`");
}

/// 7.2: `.cp` — el tramo «sin plegar» sale con el código 4 (auxiliar/sin asignar de ORIPA);
/// montaña 2, valle 3, contorno 1. Sin «sin plegar» no hay ni un 4.
#[test]
fn cp_exporta_unfolded_como_auxiliar() {
    let codigos = |txt: &str| -> Vec<i64> {
        txt.lines().map(|l| l.split_whitespace().next().unwrap().parse().unwrap()).collect()
    };
    let (d, _) = documento(true);
    let cp = d.to_crease_pattern().unwrap();
    let txt = formats::cp::to_cp(&cp);
    let c = codigos(&txt);
    assert_eq!(c.len(), cp.creases.len(), "una linea por pliegue");
    let n = |k: i64| c.iter().filter(|x| **x == k).count();
    assert_eq!(n(4), 3, "la horizontal sin plegar (3 tramos) sale con el codigo 4: {txt}");
    assert_eq!(n(2), 3, "montana = 2");
    assert_eq!(n(3), 3, "valle = 3");
    assert_eq!(n(1), cuenta(&cp, CreaseAssignment::Border), "contorno = 1");
    assert!(c.iter().all(|k| (1..=4).contains(k)), "ningun otro codigo: {c:?}");
    // Sin «sin plegar», ningun 4.
    let (d0, _) = documento(false);
    let t0 = formats::cp::to_cp(&d0.to_crease_pattern().unwrap());
    assert_eq!(codigos(&t0).iter().filter(|k| **k == 4).count(), 0);
    // Es un `.cp` valido: vuelve a entrar con la misma geometria y la misma cuenta por tipo.
    let vuelta = formats::cp::parse(&txt);
    assert!(vuelta.notes.is_empty(), "sin avisos: {:?}", vuelta.notes);
    assert_eq!(vuelta.cp.creases.len(), cp.creases.len());
    for (a, b) in cp.creases.iter().zip(&vuelta.cp.creases) {
        assert_eq!(cp.vertices[a.v0].position, vuelta.cp.vertices[b.v0].position, "bit a bit");
        assert_eq!(cp.vertices[a.v1].position, vuelta.cp.vertices[b.v1].position, "bit a bit");
    }
    assert_eq!(cuenta(&vuelta.cp, CreaseAssignment::Flat), 3);
}

/// Dos documentos con el MISMO trazo horizontal: uno como valle «sin plegar» y otro como
/// referencia (la construcción gris de hoy), mas una montaña normal para que haya algo de color.
fn par_sin_plegar_y_referencia() -> (EditorDocument, EditorDocument) {
    let mut a = EditorDocument::new(2.0, 8).unwrap();
    a.add_crease((0.5, 0.0), (0.5, 2.0), S::Mountain).unwrap().unwrap();
    let h = a.add_crease((0.0, 1.0), (2.0, 1.0), S::Valley).unwrap().unwrap();
    a.set_stroke_info(h, StrokeInfo { fold: FoldState::Unfolded, ..StrokeInfo::default() })
        .unwrap();
    let mut b = EditorDocument::new(2.0, 8).unwrap();
    b.add_crease((0.5, 0.0), (0.5, 2.0), S::Mountain).unwrap().unwrap();
    b.add_reference((0.0, 1.0), (2.0, 1.0)).unwrap().unwrap();
    (a, b)
}

/// 7.3: en SVG, PDF (y PNG) el trazo «sin plegar» sale como `Stroke::Auxiliary` — idéntico, en
/// ambos perfiles, a la construcción gris de una referencia; ni rojo/azul de pliegue ni
/// contado como valle.
#[test]
fn svg_y_pdf_exportan_unfolded_en_gris() {
    use formats::style::ExportProfile;
    let (a, b) = par_sin_plegar_y_referencia();
    for perfil in [ExportProfile::Color, ExportProfile::Print] {
        assert_eq!(
            formats::svg::to_svg_with(&a, perfil),
            formats::svg::to_svg_with(&b, perfil),
            "SVG {perfil:?}: «sin plegar» = trazo auxiliar"
        );
        let opts = formats::pdf::PdfOptions { profile: perfil, ..Default::default() };
        assert_eq!(
            formats::pdf::to_pdf(&a, &opts),
            formats::pdf::to_pdf(&b, &opts),
            "PDF {perfil:?}: «sin plegar» = trazo auxiliar"
        );
    }
    // Y explicito en el SVG a color: el valle azul NO aparece y el gris de construccion SI.
    let svg = formats::svg::to_svg(&a);
    assert!(!svg.contains("#3373e6"), "no hay valle azul");
    assert!(svg.contains("#738c9e"), "gris auxiliar");
    assert!(svg.contains("#d94033"), "la montana normal sigue roja");
    // PNG: misma regla (no se pide en la spec, pero un export distinto a los otros seria un bug).
    let png_a = formats::raster::to_png(&a, &Default::default()).unwrap();
    let png_b = formats::raster::to_png(&b, &Default::default()).unwrap();
    assert_eq!(png_a, png_b, "PNG: «sin plegar» = trazo auxiliar");
}

/// 7.4: lo exportado con tramos «sin plegar» y reimportado (FOLD, `.cp`, SVG, PDF) devuelve esos
/// tramos como `Reference` (asignacion `Flat`) y NADA mas: ni identidad «sin plegar» (solo
/// `.origami` la conserva) ni otros roles. M/V siguen siendo `MvReal`.
#[test]
fn reimportar_unfolded_vuelve_referencia() {
    use engine::assignment::role::CreaseRole;
    use formats::registry::{ImportOutcome, Scope, REGISTRY};
    use formats::style::ExportProfile;

    let (d, _) = documento(true);
    let cp = d.to_crease_pattern().unwrap();
    let fold = formats::fold::to_fold(&cp).into_bytes();
    let dot_cp = formats::cp::to_cp(&cp).into_bytes();
    let svg = formats::svg::to_svg_with(&d, ExportProfile::Color).into_bytes();
    let pdf = formats::pdf::to_pdf(&d, &Default::default());

    // FOLD y `.cp` salen del CP planarizado (la horizontal son 3 tramos); SVG y PDF, del documento
    // (un trazo por elemento): (pliegues M/V, tramos planos) esperados en cada uno. El PDF trae
    // ademas la leyenda de la pagina, que el import NO lee como pliegues (7.6).
    let casos =
        [("FOLD", fold, 6, 3), (".cp", dot_cp, 6, 3), ("SVG", svg, 2, 1), ("PDF", pdf, 2, 1)];
    for (nombre, bytes, esperados_mv, esperados_planos) in casos {
        let p = match REGISTRY.import(&bytes, None, Scope::Pattern) {
            Ok(ImportOutcome::Pattern(p)) => p,
            Ok(ImportOutcome::Project(_)) => panic!("{nombre}: era un patron"),
            Err(e) => panic!("{nombre}: no reimporta: {e:?}"),
        };
        let roles = p.roles.as_ref().unwrap_or_else(|| panic!("{nombre}: sin roles"));
        assert_eq!(roles.len(), p.cp.creases.len(), "{nombre}: roles 1:1");
        let planos: Vec<_> =
            p.cp.creases
                .iter()
                .zip(roles)
                .filter(|(c, _)| c.assignment == CreaseAssignment::Flat)
                .collect();
        assert!(!planos.is_empty(), "{nombre}: los tramos sin plegar vuelven");
        for (_, r) in &planos {
            assert_eq!(**r, CreaseRole::Reference, "{nombre}: vuelven como Reference");
        }
        // Y ni un solo rol salvo MvReal, Border y Reference: la identidad no sobrevive.
        for r in roles {
            assert!(
                matches!(r, CreaseRole::MvReal | CreaseRole::Border | CreaseRole::Reference),
                "{nombre}: rol inesperado {r:?}"
            );
        }
        // Los pliegues reales M/V que no se marcaron siguen M/V.
        let mv =
            p.cp.creases
                .iter()
                .filter(|c| {
                    matches!(c.assignment, CreaseAssignment::Mountain | CreaseAssignment::Valley)
                })
                .count();
        assert_eq!(mv, esperados_mv, "{nombre}: la vertical y la diagonal siguen M/V");
        assert_eq!(
            planos.len(),
            esperados_planos,
            "{nombre}: la horizontal vuelve como referencia"
        );
    }
}

/// 7.6: el PDF que exporta este proyecto, CON su leyenda, vuelve a entrar con TODOS los pliegues
/// del dibujo y NINGUNO de la leyenda: las mismas cuentas M, V y planos que el SVG del mismo
/// documento, la misma geometria que el PDF sin leyenda, y ningun pliegue fuera del papel. En los
/// dos perfiles: en el de Impresion la montana es negro continuo, como el contorno.
#[test]
fn pdf_propio_reimporta_sin_perder_pliegues_ni_leer_la_leyenda() {
    use formats::registry::{ImportOutcome, Scope, REGISTRY};
    use formats::style::ExportProfile;

    let importa = |nombre: &str, bytes: &[u8]| match REGISTRY.import(bytes, None, Scope::Pattern) {
        Ok(ImportOutcome::Pattern(p)) => p.cp,
        Ok(ImportOutcome::Project(_)) => panic!("{nombre}: era un patron"),
        Err(e) => panic!("{nombre}: no reimporta: {e:?}"),
    };
    let cuentas = |cp: &engine::cp::CreasePattern| {
        (
            cuenta(cp, CreaseAssignment::Mountain),
            cuenta(cp, CreaseAssignment::Valley),
            cuenta(cp, CreaseAssignment::Flat),
        )
    };
    // Los pliegues (no el contorno), como pares de extremos ordenados y redondeados, relativos a
    // la esquina del dibujo: sin pie, la pagina centra el papel en otra altura.
    let pliegues = |cp: &engine::cp::CreasePattern| {
        let x0 = cp.vertices.iter().map(|v| v.position.x).fold(f64::INFINITY, f64::min);
        let y0 = cp.vertices.iter().map(|v| v.position.y).fold(f64::INFINITY, f64::min);
        let mut v: Vec<_> = cp
            .creases
            .iter()
            .filter(|c| c.assignment != CreaseAssignment::Border)
            .map(|c| {
                let r = |i: usize| {
                    let p = cp.vertices[i].position;
                    (((p.x - x0) * 1e3).round() as i64, ((p.y - y0) * 1e3).round() as i64)
                };
                let (a, b) = (r(c.v0), r(c.v1));
                (a.min(b), a.max(b), format!("{:?}", c.assignment))
            })
            .collect();
        v.sort();
        v
    };

    let (d, _) = documento(true);
    // La referencia es el SVG a COLOR (el de Impresion vuelve igual desde la 11.6b: ver
    // `svg_impresion_reimporta_sin_perder_la_montana`).
    let svg = importa("SVG", formats::svg::to_svg_with(&d, ExportProfile::Color).as_bytes());
    assert_eq!(cuentas(&svg), (1, 1, 1), "el SVG es la referencia (M, V, planos)");
    for perfil in [ExportProfile::Color, ExportProfile::Print] {
        let con = formats::pdf::PdfOptions { profile: perfil, ..Default::default() };
        let sin = formats::pdf::PdfOptions { legend: false, ..con };
        let pdf = importa("PDF", &formats::pdf::to_pdf(&d, &con));
        let pdf_sin = importa("PDF sin leyenda", &formats::pdf::to_pdf(&d, &sin));

        assert_eq!(cuentas(&pdf), cuentas(&svg), "{perfil:?}: (M, V, planos) del PDF = SVG");
        assert_eq!(pliegues(&pdf), pliegues(&pdf_sin), "{perfil:?}: la leyenda no aporta pliegues");

        // Ningun pliegue fuera del contorno del papel: la leyenda va DEBAJO de el.
        let bordes: Vec<_> =
            pdf.creases.iter().filter(|c| c.assignment == CreaseAssignment::Border).collect();
        assert!(!bordes.is_empty(), "{perfil:?}: el contorno del papel sobrevive");
        let ys = |cs: &[&engine::cp::Crease]| {
            cs.iter()
                .flat_map(|c| [c.v0, c.v1])
                .map(|i| pdf.vertices[i].position.y)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), y| (lo.min(y), hi.max(y)))
        };
        let (papel_lo, _) = ys(&bordes);
        let todos: Vec<_> = pdf.creases.iter().collect();
        let (lo, _) = ys(&todos);
        assert!(lo >= papel_lo - 1e-6, "{perfil:?}: hay trazos bajo el papel ({lo} < {papel_lo})");
    }
}

/// 7.2 (complemento): el corte (kirigami) no tiene codigo propio en `.cp`: sale como 1, el CUT
/// de ORIPA («bordes del papel o cortes»), no como 4 (que lo volveria una referencia).
#[test]
fn cp_exporta_el_corte_como_codigo_1() {
    let mut d = EditorDocument::new(2.0, 8).unwrap();
    d.add_crease((0.5, 0.0), (0.5, 2.0), S::Mountain).unwrap().unwrap();
    d.add_crease((0.0, 1.5), (0.5, 1.5), S::Cut).unwrap().unwrap();
    let cp = d.to_crease_pattern().unwrap();
    let cortes = cuenta(&cp, CreaseAssignment::Cut);
    assert!(cortes > 0, "el fixture tiene un corte");
    let txt = formats::cp::to_cp(&cp);
    let unos = txt.lines().filter(|l| l.starts_with("1 ")).count();
    assert_eq!(unos, cuenta(&cp, CreaseAssignment::Border) + cortes, "borde y corte = 1: {txt}");
    assert!(!txt.lines().any(|l| l.starts_with("4 ")), "ningun corte sale como auxiliar");
}

/// 11.6b (de la 7.6): el SVG que exporta este proyecto con el perfil de IMPRESION (montana negra
/// continua, como el contorno; valle negro discontinuo) vuelve a entrar con las MISMAS cuentas
/// (M, V, planos) y los mismos pliegues que el SVG a color. Un SVG AJENO con el mismo dibujo (sin
/// la marca del export) se sigue leyendo como hoy: el negro continuo es ambiguo y no se adivina.
#[test]
fn svg_impresion_reimporta_sin_perder_la_montana() {
    use formats::registry::{ImportOutcome, Scope, REGISTRY};
    use formats::style::ExportProfile;

    let importa = |texto: &str| match REGISTRY.import(texto.as_bytes(), None, Scope::Pattern) {
        Ok(ImportOutcome::Pattern(p)) => p,
        Ok(ImportOutcome::Project(_)) => panic!("era un patron"),
        Err(e) => panic!("no reimporta: {e:?}"),
    };
    let cuentas = |cp: &engine::cp::CreasePattern| {
        (
            cuenta(cp, CreaseAssignment::Mountain),
            cuenta(cp, CreaseAssignment::Valley),
            cuenta(cp, CreaseAssignment::Flat),
            cuenta(cp, CreaseAssignment::Border),
        )
    };
    let (mut d, _) = documento(true);
    // Un corte: negro continuo y TAN grueso como el contorno en Impresion; sigue siendo borde.
    d.add_crease((1.5, 0.0), (1.5, 0.5), S::Cut).unwrap().unwrap();
    let texto_color = formats::svg::to_svg_with(&d, ExportProfile::Color);
    assert!(!texto_color.contains(formats::svg::PRINT_MARK), "el SVG a color no cambia");
    let color = importa(&texto_color);
    let texto = formats::svg::to_svg_with(&d, ExportProfile::Print);
    let impresion = importa(&texto);
    assert_eq!(cuentas(&color.cp).0, 1, "la referencia: el SVG a color trae su montana");
    assert_eq!(cuentas(&impresion.cp), cuentas(&color.cp), "(M, V, planos, borde) = color");
    assert_eq!(impresion.cp.vertices.len(), color.cp.vertices.len());

    assert_eq!(cuentas(&impresion.cp).3, 5, "4 lados del papel + el corte");

    // El mismo dibujo SIN la marca del export (un SVG ajeno): como hasta ahora, la montana
    // negra continua no se distingue del contorno y se avisa.
    let ajeno = texto.replace(formats::svg::PRINT_MARK, "");
    assert_ne!(ajeno, texto, "el SVG de impresion lleva la marca");
    let ajeno = importa(&ajeno);
    assert_eq!(cuentas(&ajeno.cp).0, 0, "el ajeno no gana montanas por adivinacion");
    assert!(!ajeno.warnings.is_empty(), "y se avisa del convenio del guion: {:?}", ajeno.warnings);
}
