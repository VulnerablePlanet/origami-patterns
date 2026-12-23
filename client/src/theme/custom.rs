//! Los temas que crea el usuario: sus datos, qué colores salen de cuáles y si se leen.

use super::{Palette, ThemeId};
use bevy_egui::egui;
use egui::Color32;
use uuid::Uuid;

/// Un tema creado por el usuario.
#[derive(Debug, Clone, PartialEq)]
pub struct CustomTheme {
    pub id: Uuid,
    pub name: String,
    pub palette: Palette,
}

/// El tema elegido: uno de serie o uno propio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeChoice {
    BuiltIn(ThemeId),
    Custom(Uuid),
}

impl Default for ThemeChoice {
    fn default() -> Self {
        ThemeChoice::BuiltIn(ThemeId::default())
    }
}

impl ThemeChoice {
    /// Cómo se guarda: el nombre interno de uno de serie o el identificador de uno propio.
    pub fn key(self) -> String {
        match self {
            ThemeChoice::BuiltIn(id) => id.key().to_string(),
            ThemeChoice::Custom(id) => id.to_string(),
        }
    }

    pub fn from_key(key: &str) -> Option<ThemeChoice> {
        ThemeId::from_key(key)
            .map(ThemeChoice::BuiltIn)
            .or_else(|| Uuid::parse_str(key).ok().map(ThemeChoice::Custom))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Interface,
    Canvas,
    Tree,
    Creases,
    Notices,
}

impl Group {
    pub const ALL: [Group; 5] =
        [Group::Interface, Group::Canvas, Group::Tree, Group::Creases, Group::Notices];

    pub fn label(self) -> &'static str {
        match self {
            Group::Interface => "Interfaz",
            Group::Canvas => "Lienzo",
            Group::Tree => "Árbol",
            Group::Creases => "Pliegues",
            Group::Notices => "Avisos",
        }
    }
}

/// Un color de la paleta: cómo se guarda, cómo se enseña y dónde está.
pub struct Field {
    pub key: &'static str,
    pub group: Group,
    pub label: &'static str,
    /// Es de los principales, y se llama así entre ellos.
    pub main: Option<&'static str>,
    pub color: fn(&mut Palette) -> &mut Color32,
}

macro_rules! fields {
    ($($name:ident, $group:ident, $label:literal, $main:expr;)*) => {
        &[$(Field {
            key: stringify!($name),
            group: Group::$group,
            label: $label,
            main: $main,
            color: |p| &mut p.$name,
        }),*]
    };
}

/// Todos los colores que se pueden cambiar.
pub const FIELDS: &[Field] = fields! {
    panel, Interface, "Paneles", Some("Paneles y barras");
    text, Interface, "Texto", Some("Texto");
    accent, Interface, "Acento", Some("Acento");
    canvas, Canvas, "Fondo", Some("Fondo del lienzo");
    sheet, Canvas, "Papel", Some("Papel");
    raised, Interface, "Ventanas y menús", None;
    control, Interface, "Botones", None;
    control_hover, Interface, "Botones con el ratón encima", None;
    line, Interface, "Líneas y bordes", None;
    text_weak, Interface, "Texto secundario", None;
    on_accent, Interface, "Texto sobre el acento", None;
    sheet_edge, Canvas, "Borde del papel", None;
    grid, Canvas, "Rejilla", None;
    axis, Tree, "Eje de simetría", None;
    bone, Tree, "Huesos", None;
    tip, Tree, "Puntas", None;
    joint, Tree, "Articulaciones", None;
    mountain, Creases, "Montaña", None;
    valley, Creases, "Valle", None;
    cut, Creases, "Corte", None;
    reference, Creases, "Referencia", None;
    selected, Creases, "Selección", None;
    ok, Notices, "Correcto", None;
    warning, Notices, "Aviso", None;
    error, Notices, "Error", None;
};

pub fn to_hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// `#RRGGBB`, con o sin almohadilla.
pub fn from_hex(text: &str) -> Option<Color32> {
    let digits = text.trim().trim_start_matches('#');
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(digits, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

impl CustomTheme {
    pub fn to_json(&self) -> serde_json::Value {
        let mut palette = self.palette;
        let colors: serde_json::Map<_, _> = FIELDS
            .iter()
            .map(|f| (f.key.to_string(), to_hex(*(f.color)(&mut palette)).into()))
            .collect();
        serde_json::json!({ "id": self.id.to_string(), "name": self.name, "colors": colors })
    }

    /// Sin identificador no es un tema; un color que falte o no se entienda se toma del de serie.
    pub fn from_json(v: &serde_json::Value) -> Option<CustomTheme> {
        let id = Uuid::parse_str(v["id"].as_str()?).ok()?;
        let name = v["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or("Mi tema");
        let color = |key: &str| v["colors"][key].as_str().and_then(from_hex);
        let light = color("panel").is_some_and(|c| !is_dark(c));
        let base = if light { ThemeId::Light } else { ThemeId::Graphite };
        let mut palette = *base.palette();
        for field in FIELDS {
            if let Some(c) = color(field.key) {
                *(field.color)(&mut palette) = c;
            }
        }
        palette.dark = !light;
        Some(CustomTheme { id, name: name.to_string(), palette })
    }
}

/// Luminancia relativa (WCAG 2).
fn luminance(c: Color32) -> f32 {
    let l = egui::Rgba::from(c);
    0.2126 * l.r() + 0.7152 * l.g() + 0.0722 * l.b()
}

/// Contraste WCAG 2 entre dos colores opacos: de 1 (iguales) a 21.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Blanco o negro, el que más se vea encima.
fn ink_on(back: Color32) -> Color32 {
    if contrast(Color32::WHITE, back) >= contrast(Color32::BLACK, back) {
        Color32::WHITE
    } else {
        Color32::BLACK
    }
}

fn is_dark(c: Color32) -> bool {
    ink_on(c) == Color32::WHITE
}

/// Recalcula los secundarios a partir de los principales. Los que tienen significado propio
/// (pliegues, árbol, avisos) no se tocan.
pub fn derive(p: &mut Palette) {
    let toward_text = |t| Palette::mix(p.panel, p.text, t);
    p.raised = toward_text(0.05);
    p.control = toward_text(0.10);
    p.control_hover = toward_text(0.17);
    p.line = toward_text(0.15);
    p.text_weak = Palette::mix(p.text, p.panel, 0.27);
    p.on_accent = ink_on(p.accent);
    p.grid = Palette::mix(p.sheet, ink_on(p.sheet), 0.13);
    p.dark = is_dark(p.panel);
}

/// Un color que no se distingue de su fondo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hard {
    pub what: &'static str,
    pub contrast: f32,
    pub least: f32,
}

type Pick = fn(&mut Palette) -> &mut Color32;

/// Qué se pinta sobre qué, y el contraste que pide WCAG AA: 4,5 el texto y 3 lo gráfico.
const PAIRS: &[(&str, Pick, Pick, f32)] = &[
    ("texto", |p| &mut p.text, |p| &mut p.panel, 4.5),
    ("texto", |p| &mut p.text, |p| &mut p.raised, 4.5),
    ("texto", |p| &mut p.text, |p| &mut p.control, 4.5),
    ("texto", |p| &mut p.text, |p| &mut p.control_hover, 4.5),
    ("texto secundario", |p| &mut p.text_weak, |p| &mut p.panel, 4.5),
    ("texto secundario", |p| &mut p.text_weak, |p| &mut p.raised, 4.5),
    ("texto sobre el acento", |p| &mut p.on_accent, |p| &mut p.accent, 4.5),
    ("correcto", |p| &mut p.ok, |p| &mut p.panel, 4.5),
    ("aviso", |p| &mut p.warning, |p| &mut p.panel, 4.5),
    ("error", |p| &mut p.error, |p| &mut p.panel, 4.5),
    ("borde del papel", |p| &mut p.sheet_edge, |p| &mut p.canvas, 3.0),
    ("eje de simetría", |p| &mut p.axis, |p| &mut p.canvas, 3.0),
    ("huesos", |p| &mut p.bone, |p| &mut p.canvas, 3.0),
    ("puntas", |p| &mut p.tip, |p| &mut p.canvas, 3.0),
    ("articulaciones", |p| &mut p.joint, |p| &mut p.canvas, 3.0),
    ("montaña", |p| &mut p.mountain, |p| &mut p.sheet, 3.0),
    ("valle", |p| &mut p.valley, |p| &mut p.sheet, 3.0),
    ("corte", |p| &mut p.cut, |p| &mut p.sheet, 3.0),
    ("referencia", |p| &mut p.reference, |p| &mut p.sheet, 3.0),
    ("selección", |p| &mut p.selected, |p| &mut p.sheet, 3.0),
];

/// Lo que cuesta leer en una paleta, cada cosa una vez.
pub fn hard_to_read(palette: &Palette) -> Vec<Hard> {
    let mut p = *palette;
    let mut out: Vec<Hard> = Vec::new();
    for &(what, ink, back, least) in PAIRS {
        let contrast = contrast(*ink(&mut p), *back(&mut p));
        if contrast < least && out.iter().all(|h| h.what != what) {
            out.push(Hard { what, contrast, least });
        }
    }
    out
}

/// Aclara u oscurece lo que no se lee, lo justo. Los fondos se respetan, salvo que ningún texto
/// se lea sobre todos los paneles a la vez.
pub fn fix_contrast(p: &mut Palette) {
    let fails = |p: &Palette, what| hard_to_read(p).iter().any(|h| h.what == what);
    if fails(p, "texto") {
        let far = ink_on(p.panel);
        let away = ink_on(far);
        for step in 0..=60 {
            if step <= 20 {
                p.text = Palette::mix(p.text, far, 0.15);
            } else {
                p.text = far;
                p.panel = Palette::mix(p.panel, away, 0.06);
            }
            derive(p);
            if !fails(p, "texto") {
                break;
            }
        }
    }
    for &(what, ink, back, _) in PAIRS {
        let back = *back(p);
        let (start, far) = (*ink(p), ink_on(back));
        for step in 1..=20 {
            if !fails(p, what) {
                break;
            }
            *ink(p) = Palette::mix(start, far, step as f32 / 20.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn painted(hex: [u32; 5]) -> Palette {
        let mut p = *ThemeId::Graphite.palette();
        for (field, h) in FIELDS.iter().filter(|f| f.main.is_some()).zip(hex) {
            *(field.color)(&mut p) = super::super::rgb(h);
        }
        derive(&mut p);
        p
    }

    #[test]
    fn a_theme_survives_being_saved() {
        let theme = CustomTheme {
            id: Uuid::new_v4(),
            name: "Océano «2»".into(),
            palette: painted([0x10303F, 0xE8F4F8, 0x2A9DBF, 0x0A1F29, 0xF4F1E8]),
        };
        assert_eq!(CustomTheme::from_json(&theme.to_json()), Some(theme.clone()));
        let key = ThemeChoice::Custom(theme.id).key();
        assert_eq!(ThemeChoice::from_key(&key), Some(ThemeChoice::Custom(theme.id)));
    }

    #[test]
    fn a_damaged_theme_keeps_what_can_be_understood() {
        let id = Uuid::new_v4().to_string();
        let v = serde_json::json!({ "id": id, "colors": { "panel": "#FFFFFF", "text": "rojo" } });
        let theme = CustomTheme::from_json(&v).unwrap();
        assert_eq!(theme.name, "Mi tema");
        assert_eq!(theme.palette.panel, Color32::WHITE);
        assert_eq!(theme.palette.text, ThemeId::Light.palette().text, "de un tema claro");
        assert!(!theme.palette.dark);
        assert_eq!(CustomTheme::from_json(&serde_json::json!({ "name": "sin id" })), None);
    }

    #[test]
    fn hex_codes_are_read_with_or_without_the_hash() {
        assert_eq!(from_hex("#3f75B5"), Some(Color32::from_rgb(0x3F, 0x75, 0xB5)));
        assert_eq!(from_hex(" 3F75B5 "), Some(Color32::from_rgb(0x3F, 0x75, 0xB5)));
        for bad in ["", "#3F75B", "#3F75B5F", "+3F75B", "ñoñoño"] {
            assert_eq!(from_hex(bad), None, "{bad}");
        }
    }

    /// Todos los colores de la paleta se pueden cambiar y guardar.
    #[test]
    fn every_colour_has_its_field() {
        assert_eq!(std::mem::size_of::<Palette>() / 4, FIELDS.len() + 1, "uno por color y `dark`");
        let mut p = *ThemeId::Graphite.palette();
        for (k, f) in FIELDS.iter().enumerate() {
            *(f.color)(&mut p) = Color32::from_gray(k as u8);
        }
        for (k, f) in FIELDS.iter().enumerate() {
            assert_eq!(*(f.color)(&mut p), Color32::from_gray(k as u8), "{} repetido", f.key);
        }
    }

    /// GARANTIZA que «Corregir el contraste» deja legible cualquier combinación, también las
    /// peores: todo del mismo gris, o texto y fondo casi iguales.
    #[test]
    fn fixing_the_contrast_always_ends_readable() {
        let values = [0x000000, 0x404040, 0x767676, 0x808080, 0xC0C0C0, 0xFFFFFF, 0xC03020];
        for panel in values {
            for text in values {
                for sheet in values {
                    let mut p = painted([panel, text, sheet, text, sheet]);
                    fix_contrast(&mut p);
                    let hard = hard_to_read(&p);
                    assert!(hard.is_empty(), "{panel:06X} {text:06X} {sheet:06X}: {hard:?}");
                }
            }
        }
    }

    #[test]
    fn fixing_does_not_touch_what_already_reads() {
        for id in ThemeId::ALL {
            let mut p = *id.palette();
            fix_contrast(&mut p);
            assert_eq!(p, *id.palette(), "{}", id.label());
        }
    }
}
