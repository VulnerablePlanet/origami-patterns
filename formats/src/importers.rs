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

fn patron(cp: engine::cp::CreasePattern, warnings: Vec<String>, locate: bool) -> ImportOutcome {
    ImportOutcome::Pattern(PatternImport { cp, warnings, locate_blocking: locate })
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
    Ok(PatternImport { cp: out.cp, warnings: avisos, locate_blocking: false })
}

// ---------------------------------------------------------------------------
// SVG
// ---------------------------------------------------------------------------

fn svg_note_text(n: &crate::svg_import::SvgNote) -> String {
    use crate::svg_import::SvgNote;
    match n {
        SvgNote::CurvedPath { command } => format!(
            "un path con curvas (comando {command}) se descarto entero: el motor no pliega curvas"
        ),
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
        PdfNote::CurvedPath => {
            "un trazo con curvas se descarto entero: el motor no pliega curvas".to_string()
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
        PdfNote::AuxiliaryIgnored { count } => format!(
            "{count} trazo(s) GRISES ignorados: son lineas de construccion, no pliegues"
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
        let out = crate::pdf_import::parse_pdf(input.bytes)
            .map_err(|e| ImportError::from_parser(&e, detect::unsupported_from_pdf))?;
        let avisos = out.notes.iter().filter_map(pdf_note_text).collect();
        Ok(patron(out.cp, avisos, false))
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
        assert!(pdf_note_text(&PdfNote::CurvedPath).is_some());
    }
}
