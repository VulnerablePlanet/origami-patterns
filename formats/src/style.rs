//! Convenio visual de los EXPORTS del patrón, en los dos medios en que la
//! comunidad de origami publica un crease pattern.
//!
//! La referencia es ORIPA —el editor de CP de facto de la comunidad—, cuyo
//! manual de usuario fija la leyenda textualmente (§1.1, «Main Screen»):
//!
//! > Black lines represent the edges of the paper or cuts; Red lines
//! > represent mountain folds; Blue lines represent valley folds; Grey lines
//! > represent auxiliary lines.
//!
//! De ahí sale [`ExportProfile::Color`], calcado.
//!
//! Pero ese convenio SOLO sirve en color: en una impresora B/N el rojo y el
//! azul caen a dos grises casi idénticos y se pierde justo la información más
//! importante del patrón. Los CP publicados en libro resuelven eso desde
//! siempre con el ESTILO de línea en vez del color —montaña sólida, valle
//! discontinuo—, y eso es [`ExportProfile::Print`].
//!
//! ## Por qué el CORTE se dibuja como el BORDE
//!
//! No es un descuido: es la leyenda de ORIPA al pie de la letra («the edges of
//! the paper OR CUTS»). Y es correcto, porque tras aplicar el corte el trazo ES
//! una arista libre del papel — la misma cosa que el contorno. No introduce
//! ambigüedad: el contorno es el perímetro y un corte vive DENTRO del papel,
//! así que la posición ya los distingue sin gastar un color en ello.

use editor_core::document::{Element, ElementKind, FoldState};
use engine::planar::SegmentAssignment;

/// El medio para el que se prepara el export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportProfile {
    /// Convenio de ORIPA, calcado: rojo montaña, azul valle, negro borde y
    /// corte, gris auxiliar. Es lo que un origamista reconoce en pantalla y lo
    /// que el resto del ecosistema dibuja.
    #[default]
    Color,
    /// Convenio de los CP publicados en libro: TODO negro, y la distinción
    /// montaña/valle por estilo de línea (sólida vs discontinua) en lugar de
    /// por color. Sobrevive intacto a una impresora láser en blanco y negro.
    Print,
}

/// Los cuatro papeles que un patrón distingue al dibujarse. El corte no tiene
/// entrada propia: se dibuja como [`Stroke::Border`] (ver el módulo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stroke {
    /// Contorno del papel y cortes kirigami: aristas libres, ambas.
    Border,
    Mountain,
    Valley,
    /// Líneas de referencia/construcción: ayudan a leer el patrón, no pliegan.
    Auxiliary,
}

/// Cómo se pinta un trazo. Grosor y guiones son FACTORES del tamaño del papel,
/// no medidas absolutas: así el patrón se ve igual exportado a cualquier escala
/// y en cualquier tamaño de página.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokeStyle {
    /// Color de trazo, RGB de 0 a 255.
    pub rgb: (u8, u8, u8),
    /// Multiplica el grosor base, que es `paper_size * BASE_WIDTH`.
    pub width_factor: f64,
    /// Patrón de guiones `(trazo, hueco)` como factor del tamaño del papel.
    /// `None` = línea continua.
    pub dash: Option<(f64, f64)>,
}

/// Grosor base del trazo como fracción del lado del papel. Es el valor que ya
/// usaba el export SVG desde la Fase 6.5; se conserva para que el patrón se
/// siga viendo igual.
pub const BASE_WIDTH: f64 = 0.006;

impl ExportProfile {
    /// El estilo de un trazo bajo este perfil.
    pub fn style(self, stroke: Stroke) -> StrokeStyle {
        match (self, stroke) {
            // ---- Perfil COLOR: la leyenda de ORIPA, calcada. ----
            (ExportProfile::Color, Stroke::Border) => {
                StrokeStyle { rgb: (0, 0, 0), width_factor: 1.0, dash: None }
            }
            (ExportProfile::Color, Stroke::Mountain) => {
                StrokeStyle { rgb: (0xd9, 0x40, 0x33), width_factor: 1.0, dash: None }
            }
            (ExportProfile::Color, Stroke::Valley) => {
                StrokeStyle { rgb: (0x33, 0x73, 0xe6), width_factor: 1.0, dash: None }
            }
            (ExportProfile::Color, Stroke::Auxiliary) => {
                StrokeStyle { rgb: (0x73, 0x8c, 0x9e), width_factor: 1.0, dash: Some((0.02, 0.02)) }
            }

            // ---- Perfil IMPRESIÓN: todo negro, la distinción por ESTILO. ----
            //
            // El borde va más grueso porque delimita la hoja que hay que
            // recortar: es la primera línea que el lector busca.
            (ExportProfile::Print, Stroke::Border) => {
                StrokeStyle { rgb: (0, 0, 0), width_factor: 1.6, dash: None }
            }
            (ExportProfile::Print, Stroke::Mountain) => {
                StrokeStyle { rgb: (0, 0, 0), width_factor: 1.0, dash: None }
            }
            // El guion del valle es LARGO frente al punto fino de la auxiliar:
            // a simple vista no se confunden, tampoco impresos.
            (ExportProfile::Print, Stroke::Valley) => {
                StrokeStyle { rgb: (0, 0, 0), width_factor: 1.0, dash: Some((0.025, 0.018)) }
            }
            // Fina y clara: presente para leer el patrón, nunca compitiendo con
            // los pliegues reales.
            (ExportProfile::Print, Stroke::Auxiliary) => StrokeStyle {
                rgb: (0xb0, 0xb0, 0xb0),
                width_factor: 0.6,
                dash: Some((0.006, 0.010)),
            },
        }
    }

    /// Etiqueta legible del perfil, para la UI y el pie del PDF.
    pub fn label(self) -> &'static str {
        match self {
            ExportProfile::Color => "color",
            ExportProfile::Print => "impresion",
        }
    }
}

/// El trazo que le toca a un elemento del documento.
///
/// El corte cae en [`Stroke::Border`] por la leyenda de ORIPA: tras aplicarlo
/// es una arista libre del papel, igual que el contorno.
pub fn stroke_for(assignment: SegmentAssignment) -> Stroke {
    match assignment {
        SegmentAssignment::Mountain => Stroke::Mountain,
        SegmentAssignment::Valley => Stroke::Valley,
        SegmentAssignment::Cut => Stroke::Border,
        // Nunca llega desde un documento (la integridad lo rechaza); gris de construcción.
        SegmentAssignment::Unfolded => Stroke::Auxiliary,
    }
}

/// El trazo que le toca a un ELEMENTO del documento: como [`stroke_for`], salvo que un pliegue
/// «sin plegar» (`info.fold`) sale como construcción gris ([`Stroke::Auxiliary`]) aunque su
/// marcador M/V siga siendo montaña o valle: así lo ve quien recibe el archivo, que no puede
/// plegar por él. Las referencias son siempre auxiliares.
pub fn stroke_for_element(e: &Element) -> Stroke {
    match e.kind {
        ElementKind::Crease { .. } if e.info.fold == FoldState::Unfolded => Stroke::Auxiliary,
        ElementKind::Crease { assignment, .. } => stroke_for(assignment),
        ElementKind::Reference { .. } => Stroke::Auxiliary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA la leyenda de ORIPA en el perfil de color: montaña ROJA,
    /// valle AZUL, borde y corte NEGROS, auxiliar GRIS.
    #[test]
    fn color_profile_matches_the_oripa_legend() {
        let p = ExportProfile::Color;
        assert_eq!(p.style(Stroke::Mountain).rgb, (0xd9, 0x40, 0x33), "montana roja");
        assert_eq!(p.style(Stroke::Valley).rgb, (0x33, 0x73, 0xe6), "valle azul");
        assert_eq!(p.style(Stroke::Border).rgb, (0, 0, 0), "borde negro");
        assert_eq!(p.style(Stroke::Auxiliary).rgb, (0x73, 0x8c, 0x9e), "auxiliar gris");
        // El corte comparte trazo con el borde: «edges of the paper OR CUTS».
        assert_eq!(stroke_for(SegmentAssignment::Cut), Stroke::Border);
        assert_eq!(stroke_for(SegmentAssignment::Unfolded), Stroke::Auxiliary);
    }

    /// GARANTIZA lo que hace util al perfil de impresion: en B/N nada depende
    /// del color, y montana y valle siguen siendo distinguibles.
    #[test]
    fn print_profile_survives_black_and_white() {
        let p = ExportProfile::Print;
        for s in [Stroke::Border, Stroke::Mountain, Stroke::Valley] {
            assert_eq!(p.style(s).rgb, (0, 0, 0), "{s:?} debe ser negro puro");
        }
        let m = p.style(Stroke::Mountain);
        let v = p.style(Stroke::Valley);
        assert!(m.dash.is_none(), "montana solida");
        assert!(v.dash.is_some(), "valle discontinuo: la UNICA senal en B/N");
        assert_ne!(m.dash, v.dash, "montana y valle no pueden coincidir");
    }

    /// GARANTIZA que el guion del valle no se confunde con el de la auxiliar
    /// una vez impresos: el del valle es varias veces mas largo y mas grueso.
    #[test]
    fn valley_dash_is_not_confusable_with_the_auxiliary_dash() {
        let p = ExportProfile::Print;
        let (v_on, _) = p.style(Stroke::Valley).dash.expect("valle discontinuo");
        let (a_on, _) = p.style(Stroke::Auxiliary).dash.expect("auxiliar discontinua");
        assert!(v_on > a_on * 3.0, "valle {v_on} debe destacar sobre auxiliar {a_on}");
        assert!(
            p.style(Stroke::Auxiliary).width_factor < p.style(Stroke::Valley).width_factor,
            "la auxiliar va mas fina que un pliegue real"
        );
    }
}
