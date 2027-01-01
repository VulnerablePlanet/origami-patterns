//! Los importadores de producción del [`crate::registry`]: FOLD, `.cp`, SVG, PDF, PNG y
//! el proyecto `.origami`. Cada uno envuelve a su parser y trae el mapeo de SUS notas a
//! texto para el usuario (antes vivía en el cliente, ~100 líneas por formato): añadir un
//! formato es añadir un módulo como estos y una línea en [`crate::registry::IMPORTERS`].

use crate::detect::{self, FormatKind};
use crate::registry::{ImportError, ImportInput, ImportOutcome, Importer, PatternImport, Scope};

fn texto<'a>(input: &ImportInput<'a>) -> Result<&'a str, ImportError> {
    input.text.ok_or_else(|| {
        ImportError::Malformed("el archivo no es texto ni un PNG reconocible".to_string())
    })
}

/// Un patrón cuya asignación es REAL (FOLD, `.cp`, SVG, PNG): sus roles salen de ella.
fn patron(cp: engine::cp::CreasePattern, warnings: Vec<String>, locate: bool) -> ImportOutcome {
    let roles = Some(crate::conventions::roles_from_assignments(&cp));
    ImportOutcome::Pattern(PatternImport { cp, warnings, locate_blocking: locate, roles })
}

// ---------------------------------------------------------------------------
// FOLD
// ---------------------------------------------------------------------------

pub struct FoldImporter;

impl Importer for FoldImporter {
    fn name(&self) -> &'static str {
        "FOLD"
    }
    fn kinds(&self) -> &'static [FormatKind] {
        &[FormatKind::Fold]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["fold"]
    }
    fn import(&self, input: &ImportInput<'_>) -> Result<ImportOutcome, ImportError> {
        let out = crate::fold::from_fold(texto(input)?)
            .map_err(|e| ImportError::from_parser(&e, detect::unsupported_from_fold))?;
        let mut avisos = Vec::new();
        for n in &out.notes {
            if let editor_core::import::ImportNote::DeclaredUnit(u) = n {
                // La unidad NO reescala nada (Front C): el documento no tiene tamaño
                // físico y el PDF declara el IMPRESO. Se dice y decide el usuario.
                avisos.push(format!("unidad declarada «{u}»: no se reescala"));
            }
        }
        // Las notas propias de FOLD (altura despreciable proyectada, varios modelos, un
        // archivo con diagramas…) también se muestran: se reporta, nunca es silencioso.
        avisos.extend(out.fold_notes.iter().map(crate::fold::FoldNote::text));
        Ok(patron(out.cp, avisos, false))
    }
}

// ---------------------------------------------------------------------------
// .cp
// ---------------------------------------------------------------------------

/// Los avisos de un `.cp`: líneas malformadas y cortes del modelo plegado.
fn cp_avisos(out: &crate::cp::CpOutcome) -> Vec<String> {
    let rotas =
        out.notes.iter().filter(|n| matches!(n, crate::cp::CpNote::MalformedLine { .. })).count();
    let modelo = out
        .notes
        .iter()
        .filter(|n| matches!(n, crate::cp::CpNote::UnsupportedCutModel { .. }))
        .count();
    let mut avisos = Vec::new();
    if rotas > 0 {
        avisos.push(format!("{rotas} línea(s) descartada(s) por malformadas"));
    }
    if modelo > 0 {
        avisos.push(format!("{modelo} corte(s) del modelo plegado (código 9) ignorado(s)"));
    }
    avisos
}

/// El aviso de un archivo abierto a la fuerza como `.cp`.
pub const FORCED_CP_NOTICE: &str =
    "el texto no tiene forma de .cp reconocible: se ha abierto como .cp, revisa el resultado";

pub struct CpImporter;

impl Importer for CpImporter {
    fn name(&self) -> &'static str {
        "CP de ORIPA"
    }
    fn kinds(&self) -> &'static [FormatKind] {
        &[FormatKind::Cp]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["cp"]
    }
    fn import(&self, input: &ImportInput<'_>) -> Result<ImportOutcome, ImportError> {
        let out = crate::cp::parse(texto(input)?);
        let avisos = cp_avisos(&out);
        Ok(patron(out.cp, avisos, false))
    }
}

/// «Abrir igualmente como .cp»: el parser `.cp` sobre un texto que `detect` no reconoció.
/// Sin NI UN pliegue no hay nada que abrir (no se abre un documento vacío).
pub(crate) fn import_cp_forced(input: &ImportInput<'_>) -> Result<PatternImport, ImportError> {
    let text = input.text.ok_or_else(|| {
        ImportError::Malformed(
            "el archivo no es texto UTF-8: no se puede leer como .cp".to_string(),
        )
    })?;
    let out = crate::cp::parse(text);
    if out.cp.creases.is_empty() {
        return Err(ImportError::Malformed(
            "no se encontró ni una línea con forma de pliegue: no es un .cp".to_string(),
        ));
    }
    let mut avisos = vec![FORCED_CP_NOTICE.to_string()];
    avisos.extend(cp_avisos(&out));
    let roles = Some(crate::conventions::roles_from_assignments(&out.cp));
    Ok(PatternImport { cp: out.cp, warnings: avisos, locate_blocking: false, roles })
}

// ---------------------------------------------------------------------------
// SVG
// ---------------------------------------------------------------------------

fn curved_creases_text(count: usize) -> String {
    format!(
        "{count} pliegue(s) curvo(s) importados como tramos cortos: se simulan en 3D, pero un pliegue curvo nunca queda plano"
    )
}

fn curves_ignored_text(count: usize) -> String {
    format!("{count} curva(s) sueltas o diminutas ignoradas: son marcas o adornos, no pliegues")
}

fn svg_note_text(n: &crate::svg_import::SvgNote) -> String {
    use crate::svg_import::SvgNote;
    match n {
        SvgNote::CurvedCreases { count } => curved_creases_text(*count),
        SvgNote::CurvesIgnored { count } => curves_ignored_text(*count),
        SvgNote::UnknownStroke { color } => {
            format!("trazos de color no reconocido ignorados ({color})")
        }
        SvgNote::UnsupportedStroke { color } => {
            format!("trazos fuera de alcance ignorados ({color}): cortes y pliegues libres")
        }
        SvgNote::UnsupportedTransform { name } => {
            format!("transformacion no soportada ({name}): la geometria puede entrar desplazada")
        }
        SvgNote::DashConvention => {
            "el patron distingue por GUION: los trazos negros continuos se han leido como borde, revisa si alguno era montana".to_string()
        }
        SvgNote::AllBlack => {
            "todo el patron viene en negro: no se distinguen montanas de valles (perfil de Impresion)".to_string()
        }
    }
}

pub struct SvgImporter;

impl Importer for SvgImporter {
    fn name(&self) -> &'static str {
        "SVG"
    }
    fn kinds(&self) -> &'static [FormatKind] {
        &[FormatKind::Svg]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["svg"]
    }
    fn import(&self, input: &ImportInput<'_>) -> Result<ImportOutcome, ImportError> {
        let out = crate::svg_import::parse(texto(input)?)
            .map_err(|e| ImportError::from_parser(&e, detect::unsupported_from_svg))?;
        let mut avisos: Vec<String> = out.notes.iter().map(svg_note_text).collect();
        avisos.extend(out.content_notes.iter().map(crate::svg_import::SvgContentNote::text));
        Ok(patron(out.cp, avisos, false))
    }
}

// ---------------------------------------------------------------------------
// PDF
// ---------------------------------------------------------------------------

fn pdf_note_text(n: &crate::pdf_import::PdfNote) -> Option<String> {
    use crate::pdf_import::PdfNote;
    let texto = match n {
        PdfNote::CurvedCreases { count } => curved_creases_text(*count),
        PdfNote::CurvesIgnored { count } => curves_ignored_text(*count),
        PdfNote::JoinedDashes { count } => format!(
            "{count} línea(s) discontinua(s) recompuestas: venían deshechas en rayas sueltas"
        ),
        PdfNote::SolidAsMountain { count } => format!(
            "el patrón distingue por guion: {count} trazo(s) continuos leídos como monte y los discontinuos como valle"
        ),
        PdfNote::GrayAsValley { count } => format!(
            "el patrón va en negro y gris: {count} trazo(s) grises leídos como valle y los negros como monte"
        ),
        PdfNote::PaperFromSilhouette => {
            "el papel no estaba dibujado: se ha tomado el contorno del dibujo".to_string()
        }
        PdfNote::ReachedEdge { count } => format!(
            "{count} pliegue(s) alargados hasta el borde: acababan justo antes de llegar"
        ),
        PdfNote::TrimmedAtEdge { count } => {
            format!("{count} pliegue(s) cortados en el borde: se pasaban del papel")
        }
        PdfNote::PrunedAnnotation { count } => format!(
            "{count} trazo(s) sueltos ignorados (firma, pie o anotacion, no son papel)"
        ),
        PdfNote::BorderIgnored { count } => format!(
            "{count} trazo(s) negros cerrados ignorados: no envuelven al patron (un sello o un logotipo)"
        ),
        PdfNote::SolidBlackAsMountain { count } => format!(
            "{count} trazo(s) negros continuos del interior leidos como MONTANA (el fichero distingue por guion); revisalos"
        ),
        PdfNote::DashConvention => {
            "el patron distingue por GUION: los trazos negros continuos se han leido como borde, revisa si alguno era montana".to_string()
        }
        PdfNote::HealedGaps { count } => format!(
            "{count} extremo(s) pegados a su trazo vecino: microhuecos de dibujo, no del patron"
        ),
        PdfNote::AuxiliaryAsReference { count } => format!(
            "{count} trazo(s) GRISES importados como REFERENCIA: son lineas de construccion, no pliegan hasta que los promuevas"
        ),
        PdfNote::WeldedTJunction { count } => format!(
            "{count} trazo(s) partidos donde otro pliegue moria encima: ahi ahora hay un vertice de verdad"
        ),
        PdfNote::MergedNearbyVertices { count, longest } => format!(
            "{count} vertice(s) fundidos con otro que tenian a un pelo (el mayor se movio {longest:.3}): eran el mismo punto dibujado dos veces"
        ),
        PdfNote::SplitAtNearbyVertex { count, longest } => format!(
            "{count} trazo(s) partidos en un vertice que caia a un pelo sin tocarlos (el mayor se movio {longest:.3}): ahora comparten vertice de verdad"
        ),
        PdfNote::AuxiliaryAtBlockingVertex { positions } => {
            let donde = positions
                .iter()
                .take(3)
                .map(|(x, y)| format!("({x:.1}, {y:.1})"))
                .collect::<Vec<_>>()
                .join(", ");
            let mas = positions.len().saturating_sub(3);
            format!(
                "{} linea(s) GRISES de construccion parten de un vertice que BLOQUEA el plegado, en {donde}{}: no se han convertido en pliegue; si el autor queria uno ahi, dibujalo tu",
                positions.len(),
                if mas > 0 { format!(" y {mas} mas") } else { String::new() }
            )
        }
        PdfNote::TrimmedOvershoot { count, longest } => format!(
            "{count} trazo(s) recortados hasta el nudo por el que pasaban (el rabillo mayor medía {longest:.3}): estaban dibujados de mas"
        ),
        // No se dice aqui: el aviso de asignacion lo da quien tiene el documento ya
        // importado (`avisos_de_asignacion` del cliente, el mismo para TODOS los
        // formatos). Darlo tambien desde el PDF lo repetiria con otras cifras.
        PdfNote::AssignmentNotMountainValley { .. } => return None,
    };
    Some(texto)
}

const PDF_WITH_IMAGE: &str =
    "el PDF no trae lineas, sino una imagen del patron: se ha leido de sus colores y su rejilla; \
     revisa el patron";

pub struct PdfImporter;

impl Importer for PdfImporter {
    fn name(&self) -> &'static str {
        "PDF vectorial"
    }
    fn kinds(&self) -> &'static [FormatKind] {
        &[FormatKind::Pdf]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["pdf"]
    }
    fn import(&self, input: &ImportInput<'_>) -> Result<ImportOutcome, ImportError> {
        let out = match crate::pdf_import::parse_pdf(input.bytes) {
            Ok(out) => out,
            Err(e) => {
                // Sin lineas, quiza lleve el patron como imagen. Si tampoco se lee asi, el motivo
                // que se da es el del PDF.
                let image = crate::pdf_import::embedded_image(input.bytes);
                return match image.map(|i| crate::raster_import::parse_image(&i)) {
                    Some(Ok(out)) => {
                        let mut avisos = vec![PDF_WITH_IMAGE.to_string()];
                        avisos.extend(out.notes.iter().filter_map(raster_note_text));
                        Ok(patron(out.cp, avisos, true))
                    }
                    _ => Err(ImportError::from_parser(&e, detect::unsupported_from_pdf)),
                };
            }
        };
        let avisos = out.notes.iter().filter_map(pdf_note_text).collect();
        // Los roles del PDF los decide su convencion de colores, no su asignacion leida.
        Ok(ImportOutcome::Pattern(PatternImport {
            cp: out.cp,
            warnings: avisos,
            locate_blocking: false,
            roles: Some(out.roles),
        }))
    }
}

// ---------------------------------------------------------------------------
// PNG
// ---------------------------------------------------------------------------

fn raster_note_text(n: &crate::raster_import::RasterNote) -> Option<String> {
    use crate::raster_import::RasterNote;
    match n {
        RasterNote::PitchTooFine { pitch } => Some(format!(
            "la rejilla detectada es muy fina ({pitch:.1} px por celda): la lectura de colores puede fallar"
        )),
        RasterNote::PartlyRecognized { coverage } => Some(format!(
            "se reconocio el {:.0} % del dibujo: las lineas que no siguen la rejilla (ni rectas ni con una pendiente pequena) no se importaron; revisa el patron",
            coverage * 100.0
        )),
        RasterNote::NoFolds => Some(
            "no se reconocio ninguna montana ni valle: si el patron viene en blanco y negro, el color no los distingue".to_string()
        ),
        // Su texto y su localización los da quien tiene el documento ya importado
        // (coordenadas de papel): el import pide `locate_blocking`.
        RasterNote::AngledDegreeTwo { .. } => None,
    }
}

pub struct PngImporter;

impl Importer for PngImporter {
    fn name(&self) -> &'static str {
        "PNG en rejilla"
    }
    fn kinds(&self) -> &'static [FormatKind] {
        &[FormatKind::Png]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["png"]
    }
    fn import(&self, input: &ImportInput<'_>) -> Result<ImportOutcome, ImportError> {
        let out = crate::raster_import::parse_png(input.bytes)
            .map_err(|e| ImportError::from_parser(&e, detect::unsupported_from_raster))?;
        let avisos = out.notes.iter().filter_map(raster_note_text).collect();
        Ok(patron(out.cp, avisos, true))
    }
}

// ---------------------------------------------------------------------------
// .origami
// ---------------------------------------------------------------------------

pub struct OrigamiImporter;

impl Importer for OrigamiImporter {
    fn name(&self) -> &'static str {
        "Proyecto .origami"
    }
    fn scope(&self) -> Scope {
        Scope::Project
    }
    // `detect` lo clasifica como «proyecto de este editor» (no soportado COMO PATRÓN):
    // el registro lo llama por alcance, sin detección.
    fn kinds(&self) -> &'static [FormatKind] {
        &[]
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["origami"]
    }
    fn import(&self, input: &ImportInput<'_>) -> Result<ImportOutcome, ImportError> {
        let text = input.text.ok_or_else(|| {
            ImportError::Malformed(
                "el archivo no es texto UTF-8: un proyecto .origami es JSON".to_string(),
            )
        })?;
        let file = crate::project::load_project(text)
            .map_err(|e| ImportError::Malformed(e.to_string()))?;
        Ok(ImportOutcome::Project(Box::new(file)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf_import::PdfNote;

    /// AVISO ÚNICO (decisión del usuario, 2026-11-18): la nota del PDF «estos colores no
    /// son montaña/valle» NO se muestra como mensaje; el aviso genérico del cliente
    /// (`avisos_de_asignacion`) la sustituye en todos los formatos. Las demás notas del
    /// PDF siguen teniendo texto.
    #[test]
    fn nota_no_mv_sin_mensaje() {
        let nota = PdfNote::AssignmentNotMountainValley { degree_four: 196, maekawa_ok: 0 };
        assert_eq!(pdf_note_text(&nota), None);
        assert!(pdf_note_text(&PdfNote::CurvedCreases { count: 1 }).is_some());
    }
    // ---- Roles (lote 5) ---------------------------------------------------------------

    use crate::pdf_import::fixtures::{lang_sintetico, pdf_de};
    use crate::registry::{ImportOutcome, Scope, REGISTRY};
    use engine::assignment::role::CreaseRole;
    use engine::cp::CreaseAssignment;

    fn importar(bytes: &[u8]) -> PatternImport {
        match REGISTRY.import(bytes, None, Scope::Pattern).expect("importa") {
            ImportOutcome::Pattern(p) => p,
            ImportOutcome::Project(_) => panic!("era un patron"),
        }
    }

    /// GARANTIZA que los roles viajan EN PARALELO a `cp.creases` (uno por pliegue) por el
    /// registro, tambien en el camino forzado de `.cp`, y que el PDF estructural trae los suyos.
    #[test]
    fn roles_paralelos_a_creases() {
        let pdf = importar(&pdf_de(&lang_sintetico(true)));
        let roles = pdf.roles.as_ref().expect("el PDF trae roles");
        assert_eq!(roles.len(), pdf.cp.creases.len(), "1:1 con cp.creases");
        assert!(roles.contains(&CreaseRole::Contour { parity: 0 }));
        assert!(roles.contains(&CreaseRole::Reference), "el gris entra como referencia");
        // Cada rol cuadra con SU pliegue, no solo en numero: borde <=> Border, gris <=> Reference.
        for (c, r) in pdf.cp.creases.iter().zip(roles) {
            assert_eq!(c.assignment == CreaseAssignment::Border, *r == CreaseRole::Border);
            assert_eq!(c.assignment == CreaseAssignment::Flat, *r == CreaseRole::Reference);
        }
        let forzado =
            REGISTRY.import_as_cp(b"2 0 0 1 1\n3 0 1 1 0\n").expect("un .cp forzado importa");
        let roles = forzado.roles.expect("el .cp forzado trae roles");
        assert_eq!(roles, vec![CreaseRole::MvReal, CreaseRole::MvReal]);
    }

    /// GARANTIZA que un archivo con monte/valle REAL (FOLD, `.cp`, SVG, PNG) queda `MvReal`,
    /// con el borde en `Border` y SIN cambiar ni una asignacion: roles = informacion anadida.
    #[test]
    fn mv_real_en_fold_cp_svg_png() {
        use editor_core::document::EditorDocument;
        use engine::planar::SegmentAssignment;

        let fold = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1],[0.5,0.5]],
            "edges_vertices":[[0,1],[1,2],[2,3],[3,0],[0,4],[4,2],[1,4],[4,3]],
            "edges_assignment":["B","B","B","B","M","V","M","V"]}"#;
        let cp_txt = "1 0 0 1 0\n1 1 0 1 1\n1 1 1 0 1\n1 0 1 0 0\n2 0 0 1 1\n3 1 0 0 1\n";
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.add_crease((0.5, 0.0), (0.5, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((1.5, 0.0), (1.5, 2.0), SegmentAssignment::Valley).unwrap().unwrap();
        d.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let svg = crate::svg::to_svg(&d);
        let png = crate::raster::to_png(&d, &Default::default()).expect("png");

        for (nombre, bytes) in [
            ("FOLD", fold.as_bytes().to_vec()),
            (".cp", cp_txt.as_bytes().to_vec()),
            ("SVG", svg.into_bytes()),
            ("PNG", png),
        ] {
            let p = importar(&bytes);
            let roles = p.roles.as_ref().unwrap_or_else(|| panic!("{nombre}: sin roles"));
            assert_eq!(roles.len(), p.cp.creases.len(), "{nombre}: 1:1");
            let mut m_v = 0;
            for (c, r) in p.cp.creases.iter().zip(roles) {
                match c.assignment {
                    CreaseAssignment::Mountain | CreaseAssignment::Valley => {
                        assert_eq!(*r, CreaseRole::MvReal, "{nombre}: M/V real");
                        m_v += 1;
                    }
                    CreaseAssignment::Border => assert_eq!(*r, CreaseRole::Border, "{nombre}"),
                    other => panic!("{nombre}: asignacion inesperada {other:?}"),
                }
            }
            assert!(m_v >= 2, "{nombre}: hay montes y valles ({m_v})");
        }
    }

    /// GARANTIZA que lo auxiliar del archivo es una REFERENCIA, no un pliegue ni un descarte:
    /// `.cp` codigo 4 (y el 0, AUX), FOLD `F` y FOLD `U`, con su geometria intacta.
    #[test]
    fn cp_codigo_4_es_referencia() {
        let cp_txt =
            "1 0 0 1 0\n1 1 0 1 1\n1 1 1 0 1\n1 0 1 0 0\n2 0 0 1 1\n4 1 0 0 1\n0 0 0.5 1 0.5\n";
        let p = importar(cp_txt.as_bytes());
        let roles = p.roles.expect("roles");
        assert_eq!(p.cp.creases.len(), 7, "ninguna linea se descarta");
        assert_eq!(roles[5], CreaseRole::Reference, "codigo 4");
        assert_eq!(roles[6], CreaseRole::Reference, "codigo 0 (AUX)");
        assert_eq!(roles[4], CreaseRole::MvReal);
        let a = p.cp.vertices[p.cp.creases[5].v0].position;
        let b = p.cp.vertices[p.cp.creases[5].v1].position;
        assert_eq!(((a.x, a.y), (b.x, b.y)), ((1.0, 0.0), (0.0, 1.0)), "geometria intacta");

        let fold = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1]],
            "edges_vertices":[[0,1],[1,2],[2,3],[3,0],[0,2],[1,3]],
            "edges_assignment":["B","B","B","B","F","U"]}"#;
        let p = importar(fold.as_bytes());
        let roles = p.roles.expect("roles");
        assert_eq!(&roles[..4], &[CreaseRole::Border; 4]);
        assert_eq!(&roles[4..], &[CreaseRole::Reference, CreaseRole::Reference], "F y U");
    }

    /// GARANTIZA que la nota «estos colores no son M/V» ALIMENTA la clasificacion (el PDF de
    /// Lang sale estructural) y NO se muestra: ni un aviso del importador sobre ella. Y la
    /// mitad negativa: un PDF M/V de verdad no es estructural.
    #[test]
    fn nota_no_mv_alimenta_roles_sin_mensaje() {
        let bytes = pdf_de(&lang_sintetico(false));
        let p = importar(&bytes);
        // La nota existe (la dispara el criterio de Maekawa) y es lo que decide la convencion...
        let notas = crate::pdf_import::parse_pdf(&bytes).expect("importa").notes;
        assert!(notas.iter().any(|n| matches!(n, PdfNote::AssignmentNotMountainValley { .. })));
        // ...pero no genera mensaje: los avisos son los de las demas notas, ni uno mas.
        let esperados: Vec<String> = notas.iter().filter_map(pdf_note_text).collect();
        assert_eq!(p.warnings, esperados, "ni un mensaje sobre la asignacion");
        assert_eq!(esperados.len(), notas.len() - 1, "solo la nota no-M/V calla");
        let roles = p.roles.expect("roles");
        for esperado in [
            CreaseRole::Contour { parity: 0 },
            CreaseRole::Contour { parity: 1 },
            CreaseRole::Ridge,
            CreaseRole::Hinge,
        ] {
            assert!(roles.contains(&esperado), "la nota alimento la clasificacion: {esperado:?}");
        }
        // Un patron M/V de verdad (rojo montana, azul valle de ORIPA) no dispara nada de esto.
        let mut mv = String::from("0 0 0 1 K [] 0 d\n0 0 m 200 0 l 200 20 l 0 20 l h S\n");
        mv.push_str("1 0 0 RG\n0 10 m 200 10 l S\n");
        for k in 5..=12 {
            let x = 10 * k;
            mv.push_str(&format!("1 0 0 RG\n{x} 10 m {x} 20 l S\n0 0 1 RG\n{x} 10 m {x} 0 l S\n"));
        }
        let roles = importar(&pdf_de(&mv)).roles.expect("roles");
        assert!(roles.iter().all(|r| matches!(r, CreaseRole::MvReal | CreaseRole::Border)));
        assert!(roles.contains(&CreaseRole::MvReal));
        // Ni siquiera con los COLORES de Lang: si Maekawa se cumple (3-1 en cada cruce), la
        // asignacion leida ES monte/valle y no hay convencion estructural.
        let mut lang_mv = String::from(
            "0 0 0 1 K [] 0 d
0 0 m 200 0 l 200 20 l 0 20 l h S
",
        );
        lang_mv.push_str(
            "0.68 0 0.9 0 K
0 10 m 200 10 l S
",
        );
        for k in 5..=12 {
            let x = 10 * k;
            lang_mv.push_str(&format!(
                "0.68 0 0.9 0 K
{x} 10 m {x} 20 l S
0.65 0.55 0 0 K
{x} 10 m {x} 0 l S
"
            ));
        }
        let roles = importar(&pdf_de(&lang_mv)).roles.expect("roles");
        assert!(roles.iter().all(|r| matches!(r, CreaseRole::MvReal | CreaseRole::Border)));
        assert!(roles.contains(&CreaseRole::MvReal), "colores de Lang pero monte/valle real");
    }
}
