//! `.cp` de ORIPA (`OriLine.java`, `LoaderCP.java`) ↔ `CreasePattern` crudo.
//!
//! Formato: texto plano, UN segmento por línea, exactamente 5 tokens
//! `tipo x0 y0 x1 y1`, separados por blancos. Sin cabecera, sin unidades,
//! sin normalización — las coordenadas se usan TAL CUAL (como
//! `Double.parseDouble` en el cargador de ORIPA).
//!
//! Mapa de `OriLine.Type` (verificado contra el código fuente de ORIPA):
//! `0=AUX→Flat, 1=CUT→Border, 2=MOUNTAIN→Mountain, 3=VALLEY→Valley,
//! 4=UNASSIGNED→Flat, 9=CUT_MODEL→no soportado, resto→Flat` — tolerante,
//! como el propio `LoaderCP`: un código desconocido cae a AUX, NUNCA aborta
//! el fichero.
//!
//! # La trampa crítica: CUT de ORIPA no es `Cut` de este proyecto
//!
//! El código 1 (`CUT` en `OriLine.java`) es el CONTORNO DEL PAPEL — el
//! `CreaseAssignment::Border` de este proyecto —, NO un corte interior
//! (kirigami). Mapearlo al `Cut` de este proyecto produciría
//! `CutAtInteriorVertex` en `bar_hinge`, o peor, un patrón que pliega mal EN
//! SILENCIO. El `Cut` de este proyecto no tiene representación en `.cp`.
//!
//! El código 9 (`CUT_MODEL`) es un corte del MODELO PLEGADO, no del papel:
//! no soportado, y jamás se interpreta como `Cut` ni como `Border` — el
//! segmento se descarta y se reporta en `notes`
//! ([`CpNote::UnsupportedCutModel`]).
//!
//! # Tolerancia por línea (no por fichero)
//!
//! Una línea con un número de tokens distinto de 5, o un token no
//! parseable como número, se descarta con un [`CpNote::MalformedLine`] —
//! NUNCA aborta el resto del fichero (mismo criterio que `LoaderCP.java`).
//!
//! # Límite declarado: sin deduplicación de vértices
//!
//! A diferencia de `formats::fold` (que recibe índices de vértice
//! explícitos en `edges_vertices`), aquí cada línea aporta sus DOS propios
//! extremos crudos: dos líneas que comparten un extremo NO comparten índice
//! de vértice en el `CreasePattern` devuelto. No hace falta deduplicar por
//! identidad aquí: `editor_core::import::document_from_crease_pattern_with`
//! vuelve a trazar cada crease Mountain/Valley/Flat como un TRAZO CRUDO
//! (`EditorDocument::add_crease`) que re-planariza y funde los extremos
//! coincidentes por POSICIÓN; y el contorno Border se reconstruye por
//! adyacencia de POSICIONES cuantizadas (`border_loop`), no por identidad de
//! vértice. Ninguno de los dos caminos necesita que este parser comparta
//! índices.

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Vertex};

/// Un aviso por línea del importador `.cp`: no aborta el fichero (ver
/// doc-comment del módulo), se acumula para que la UI lo muestre. `line` es
/// 1-based (la línea tal como la vería un editor de texto).
#[derive(Debug, Clone, PartialEq)]
pub enum CpNote {
    /// Línea con un número de tokens distinto de 5, o con un token no
    /// parseable como número (`f64`): la línea se descarta, el resto del
    /// fichero sigue importándose.
    MalformedLine { line: usize, reason: String },
    /// Código 9 (`CUT_MODEL`): corte del MODELO PLEGADO, no del papel. No
    /// soportado — el segmento se descarta (nunca se convierte en `Cut` ni
    /// en `Border`).
    UnsupportedCutModel { line: usize },
}

/// Resultado de [`parse`]: el `CreasePattern` crudo (sin caras — el editor
/// las re-deriva con `planarize`, igual que en `formats::fold`) junto con
/// los avisos por línea. Mismo patrón que `formats::fold::FoldOutcome`.
#[derive(Debug)]
pub struct CpOutcome {
    pub cp: CreasePattern,
    pub notes: Vec<CpNote>,
}

/// Convierte un código `OriLine.Type` de ORIPA en la asignación de este
/// proyecto. Ver el doc-comment del módulo para la trampa CUT vs Border.
/// `None` para el código 9 (no soportado): el llamador de [`parse`] emite
/// [`CpNote::UnsupportedCutModel`] y descarta la línea.
fn map_type(code: i64) -> Option<CreaseAssignment> {
    match code {
        0 => Some(CreaseAssignment::Flat),   // AUX
        1 => Some(CreaseAssignment::Border), // CUT de ORIPA = contorno del papel
        2 => Some(CreaseAssignment::Mountain),
        3 => Some(CreaseAssignment::Valley),
        4 => Some(CreaseAssignment::Flat), // UNASSIGNED
        9 => None,                         // CUT_MODEL: no soportado
        _ => Some(CreaseAssignment::Flat), // desconocido -> AUX, tolerante
    }
}

/// Importa un `.cp` de ORIPA. Tolerante: una línea rota (≠5 tokens o token
/// no numérico) se descarta con [`CpNote::MalformedLine`], el código 9 se
/// descarta con [`CpNote::UnsupportedCutModel`] — ninguno de los dos aborta
/// el resto del fichero (ver doc-comment del módulo).
pub fn parse(text: &str) -> CpOutcome {
    let mut vertices = Vec::new();
    let mut creases = Vec::new();
    let mut notes = Vec::new();

    for (i, raw_line) in text.lines().enumerate() {
        let line_no = i + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if tokens.len() != 5 {
            notes.push(CpNote::MalformedLine {
                line: line_no,
                reason: format!("se esperaban 5 tokens, hay {}", tokens.len()),
            });
            continue;
        }

        let parsed: Result<Vec<f64>, _> = tokens.iter().map(|t| t.parse::<f64>()).collect();
        let nums = match parsed {
            Ok(v) => v,
            Err(_) => {
                notes.push(CpNote::MalformedLine {
                    line: line_no,
                    reason: "token no numérico".to_string(),
                });
                continue;
            }
        };

        let code = nums[0].round() as i64;
        let (x0, y0, x1, y1) = (nums[1], nums[2], nums[3], nums[4]);

        let assignment = match map_type(code) {
            Some(a) => a,
            None => {
                notes.push(CpNote::UnsupportedCutModel { line: line_no });
                continue;
            }
        };

        let is_boundary = matches!(assignment, CreaseAssignment::Border);
        let v0 = vertices.len();
        vertices.push(Vertex { position: nalgebra::Point2::new(x0, y0), is_boundary });
        let v1 = vertices.len();
        vertices.push(Vertex { position: nalgebra::Point2::new(x1, y1), is_boundary });
        creases.push(Crease { v0, v1, assignment, target_fold_angle: 0.0 });
    }

    CpOutcome { cp: CreasePattern { vertices, creases, faces: Vec::new() }, notes }
}

/// Código `OriLine.Type` de una asignación al EXPORTAR (la inversa de [`map_type`] en lo que
/// tiene inversa): montaña 2, valle 3, contorno 1, y 4 (UNASSIGNED) para `Flat`.
///
/// `Flat` es auxiliar/«sin plegar»: un `.cp` no distingue entre las dos cosas, y al reimportar
/// el 4 vuelve como `Flat` (referencia), de modo que fuera de `.origami` se pierde la identidad
/// «sin plegar». `Cut` (kirigami) no tiene código propio: sale como 1, el CUT de ORIPA («bordes
/// del papel O cortes»), y al volver entra como `Border`.
fn type_code(assignment: CreaseAssignment) -> u8 {
    match assignment {
        CreaseAssignment::Mountain => 2,
        CreaseAssignment::Valley => 3,
        CreaseAssignment::Border | CreaseAssignment::Cut => 1,
        CreaseAssignment::Flat => 4,
    }
}

/// Exporta un `CreasePattern` como `.cp` de ORIPA: una línea `tipo x0 y0 x1 y1` por pliegue,
/// sin cabecera. Las coordenadas salen con la representación más corta que vuelve al mismo
/// `f64` (bit a bit al reimportar con [`parse`]).
pub fn to_cp(cp: &CreasePattern) -> String {
    let mut out = String::new();
    for c in &cp.creases {
        let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
        out.push_str(&format!("{} {} {} {} {}\n", type_code(c.assignment), a.x, a.y, b.x, b.y));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA: el código `CUT` de ORIPA (1) es el CONTORNO del papel —
    /// `CreaseAssignment::Border` — y NUNCA el `Cut` (kirigami) de este
    /// proyecto. Es la trampa que existe para fijar (ver doc-comment del
    /// módulo): un mapeo por el NOMBRE en vez del SIGNIFICADO produciría
    /// `CutAtInteriorVertex` en `bar_hinge`, o un plegado silenciosamente
    /// equivocado.
    #[test]
    fn cut_de_oripa_es_border_no_cut() {
        let outcome = parse("1 0.0 0.0 1.0 0.0\n");
        assert_eq!(outcome.cp.creases.len(), 1);
        assert_eq!(outcome.cp.creases[0].assignment, CreaseAssignment::Border);
        assert_ne!(
            outcome.cp.creases[0].assignment,
            CreaseAssignment::Cut,
            "CUT de ORIPA jamás es el Cut de este proyecto"
        );
    }

    /// GARANTIZA: un código desconocido (aquí 7) cae a `Flat` — como AUX en
    /// el cargador de ORIPA —, nunca aborta la línea ni el fichero.
    #[test]
    fn codigo_desconocido_cae_a_flat() {
        let outcome = parse("7 0.0 0.0 1.0 0.0\n");
        assert_eq!(outcome.cp.creases.len(), 1);
        assert_eq!(outcome.cp.creases[0].assignment, CreaseAssignment::Flat);
    }

    /// GARANTIZA: una línea con MÁS de 5 tokens se descarta y se REPORTA —
    /// nunca aborta el resto del fichero (las líneas bien formadas antes y
    /// después de ella siguen importándose).
    #[test]
    fn linea_con_tokens_de_mas_no_aborta_el_fichero() {
        let text = "2 0.0 0.0 1.0 1.0\n3 0.0 0.0 1.0 1.0 9.9\n2 1.0 1.0 0.0 0.0\n";
        let outcome = parse(text);
        assert_eq!(outcome.cp.creases.len(), 2, "las dos líneas bien formadas SÍ importan");
        assert_eq!(outcome.notes.len(), 1, "la línea de 6 tokens se reporta");
        assert!(matches!(
            &outcome.notes[0],
            CpNote::MalformedLine { line, .. } if *line == 2
        ));
    }

    /// GARANTIZA (triangulación): la MISMA tolerancia aplica a un token no
    /// numérico, no solo a un conteo de tokens equivocado.
    #[test]
    fn linea_con_token_no_numerico_no_aborta_el_fichero() {
        let text = "2 0.0 0.0 1.0 1.0\n2 x 0.0 1.0 1.0\n3 1.0 1.0 0.0 0.0\n";
        let outcome = parse(text);
        assert_eq!(outcome.cp.creases.len(), 2, "las dos líneas numéricas SÍ importan");
        assert_eq!(outcome.notes.len(), 1, "la línea con 'x' se reporta");
        assert!(matches!(
            &outcome.notes[0],
            CpNote::MalformedLine { line, .. } if *line == 2
        ));
    }

    /// GARANTIZA: el código 9 (`CUT_MODEL`, un corte del MODELO PLEGADO, no
    /// del papel) NUNCA se interpreta como `Cut` ni como ningún otro
    /// segmento del CP — se descarta y se reporta explícitamente como no
    /// soportado.
    #[test]
    fn codigo_9_cut_model_no_soportado() {
        let outcome = parse("9 0.0 0.0 1.0 0.0\n");
        assert!(
            outcome.cp.creases.is_empty(),
            "código 9 no se convierte en ningún segmento del CP"
        );
        assert_eq!(outcome.notes.len(), 1);
        assert!(matches!(
            &outcome.notes[0],
            CpNote::UnsupportedCutModel { line } if *line == 1
        ));
    }
}
