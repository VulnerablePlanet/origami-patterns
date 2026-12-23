//! TEMAS de la aplicación: todos los colores salen de una [`Palette`].
//!
//! Un tema son DATOS, no código: la interfaz, el lienzo del árbol y el del patrón leen la
//! misma paleta. Dejar que el usuario cree el suyo será rellenar otra `Palette`.
//!
//! Los sistemas de Bevy leen [`ThemeRes`]; el código de egui, [`of`], que la recoge del propio
//! contexto y así no hay que pasarla por cada función.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use egui::{Color32, CornerRadius, Stroke};

/// Los temas que trae la aplicación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeId {
    #[default]
    Graphite,
    Carbon,
    Slate,
    Light,
    Paper,
    HighContrast,
}

impl ThemeId {
    pub const ALL: [ThemeId; 6] = [
        ThemeId::Graphite,
        ThemeId::Carbon,
        ThemeId::Slate,
        ThemeId::Light,
        ThemeId::Paper,
        ThemeId::HighContrast,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemeId::Graphite => "Grafito",
            ThemeId::Carbon => "Carbón",
            ThemeId::Slate => "Pizarra",
            ThemeId::Light => "Claro",
            ThemeId::Paper => "Papel",
            ThemeId::HighContrast => "Alto contraste",
        }
    }

    /// El nombre con el que se guarda: no cambia aunque cambie el que se enseña.
    pub fn key(self) -> &'static str {
        match self {
            ThemeId::Graphite => "graphite",
            ThemeId::Carbon => "carbon",
            ThemeId::Slate => "slate",
            ThemeId::Light => "light",
            ThemeId::Paper => "paper",
            ThemeId::HighContrast => "high-contrast",
        }
    }

    pub fn from_key(key: &str) -> Option<ThemeId> {
        ThemeId::ALL.into_iter().find(|t| t.key() == key)
    }

    pub fn palette(self) -> &'static Palette {
        match self {
            ThemeId::Graphite => &GRAPHITE,
            ThemeId::Carbon => &CARBON,
            ThemeId::Slate => &SLATE,
            ThemeId::Light => &LIGHT,
            ThemeId::Paper => &PAPER,
            ThemeId::HighContrast => &HIGH_CONTRAST,
        }
    }
}

/// Todos los colores de un tema, por la función que cumplen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// Barras y paneles.
    pub panel: Color32,
    /// Ventanas, menús y la barra flotante: un punto por encima del panel.
    pub raised: Color32,
    /// Botones y campos en reposo, y con el ratón encima.
    pub control: Color32,
    pub control_hover: Color32,
    pub line: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    /// Lo activo: la herramienta elegida, la pestaña abierta, la acción principal.
    pub accent: Color32,
    pub on_accent: Color32,

    /// Fondo del lienzo y la hoja de papel del patrón 2D.
    pub canvas: Color32,
    pub sheet: Color32,
    pub sheet_edge: Color32,
    pub grid: Color32,

    // Árbol.
    pub axis: Color32,
    pub bone: Color32,
    pub tip: Color32,
    pub joint: Color32,

    // Pliegues: el convenio de ORIPA (montaña roja, valle azul) manda en todos los temas; solo
    // cambia la claridad, para que se lean sobre su hoja.
    pub mountain: Color32,
    pub valley: Color32,
    pub cut: Color32,
    pub reference: Color32,
    pub selected: Color32,

    // Avisos.
    pub ok: Color32,
    pub warning: Color32,
    pub error: Color32,
}

impl Palette {
    /// Un color a medio camino de otro: 0 = el primero, 1 = el segundo.
    pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
        a.lerp_to_gamma(b, t)
    }

    /// El color de algo que todavía no está hecho (un trazo a medio dibujar).
    pub fn preview(&self, color: Color32) -> Color32 {
        Palette::mix(color, self.text, 0.4)
    }

    /// Las diagonales de la rejilla: más calladas que el resto.
    pub fn grid_faint(&self) -> Color32 {
        Palette::mix(self.grid, self.sheet, 0.45)
    }
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const GRAPHITE: Palette = Palette {
    dark: true,
    panel: rgb(0x2B2B2D),
    raised: rgb(0x353538),
    control: rgb(0x3E3E42),
    control_hover: rgb(0x4B4B50),
    line: rgb(0x47474B),
    text: rgb(0xE6E6E8),
    text_weak: rgb(0xA6A6AC),
    accent: rgb(0x3F75B5),
    on_accent: rgb(0xFFFFFF),
    canvas: rgb(0x1E1E20),
    sheet: rgb(0x262629),
    sheet_edge: rgb(0xD6D6DA),
    grid: rgb(0x3A3A3F),
    axis: rgb(0x9A86C8),
    bone: rgb(0x9DB8DA),
    tip: rgb(0x6CCB86),
    joint: rgb(0xE3B75C),
    mountain: rgb(0xE8604F),
    valley: rgb(0x5B95F2),
    cut: rgb(0xB67BE6),
    reference: rgb(0x8E8E96),
    selected: rgb(0x55D67A),
    ok: rgb(0x6CCB86),
    warning: rgb(0xE8B04B),
    error: rgb(0xF08070),
};

const CARBON: Palette = Palette {
    dark: true,
    panel: rgb(0x151517),
    raised: rgb(0x1F1F22),
    control: rgb(0x29292D),
    control_hover: rgb(0x37373C),
    line: rgb(0x323237),
    text: rgb(0xE8E8EA),
    text_weak: rgb(0x9A9AA2),
    accent: rgb(0x3A70B0),
    canvas: rgb(0x0C0C0D),
    sheet: rgb(0x141416),
    grid: rgb(0x2A2A2F),
    ..GRAPHITE
};

const SLATE: Palette = Palette {
    panel: rgb(0x47494D),
    raised: rgb(0x515458),
    control: rgb(0x5C5F64),
    control_hover: rgb(0x6A6E74),
    line: rgb(0x64676C),
    text: rgb(0xF4F4F5),
    text_weak: rgb(0xCBCDD1),
    accent: rgb(0x2F66A6),
    canvas: rgb(0x36383B),
    sheet: rgb(0x2B2C2F),
    grid: rgb(0x45474B),
    axis: rgb(0xB3A2DC),
    warning: rgb(0xF2C264),
    error: rgb(0xFFA69A),
    ..GRAPHITE
};

const LIGHT: Palette = Palette {
    dark: false,
    panel: rgb(0xF2F2F3),
    raised: rgb(0xFFFFFF),
    control: rgb(0xE3E3E6),
    control_hover: rgb(0xD3D3D8),
    line: rgb(0xCDCDD2),
    text: rgb(0x222226),
    text_weak: rgb(0x5F5F68),
    accent: rgb(0x2C66AA),
    on_accent: rgb(0xFFFFFF),
    canvas: rgb(0xDDDDE0),
    sheet: rgb(0xFCFCFC),
    sheet_edge: rgb(0x3A3A40),
    grid: rgb(0xD2D2D8),
    axis: rgb(0x6B52A6),
    bone: rgb(0x3E648F),
    tip: rgb(0x217A3C),
    joint: rgb(0x8F5F00),
    mountain: rgb(0xC5321F),
    valley: rgb(0x1E5FCC),
    cut: rgb(0x8038B8),
    reference: rgb(0x7A7A84),
    selected: rgb(0x14823A),
    ok: rgb(0x1F7539),
    warning: rgb(0x8A5A00),
    error: rgb(0xB3261A),
};

const PAPER: Palette = Palette {
    panel: rgb(0xEFEAE0),
    raised: rgb(0xFBF8F1),
    control: rgb(0xE1DACC),
    control_hover: rgb(0xD3CAB8),
    line: rgb(0xCCC3B1),
    text: rgb(0x2E2A23),
    text_weak: rgb(0x655D4F),
    accent: rgb(0x7A5230),
    canvas: rgb(0xDDD6C7),
    sheet: rgb(0xFCFAF4),
    sheet_edge: rgb(0x4A4337),
    grid: rgb(0xD9D1C0),
    warning: rgb(0x855300),
    ..LIGHT
};

const HIGH_CONTRAST: Palette = Palette {
    panel: rgb(0x000000),
    raised: rgb(0x0A0A0A),
    control: rgb(0x1E1E1E),
    control_hover: rgb(0x3A3A3A),
    line: rgb(0xB8B8B8),
    text: rgb(0xFFFFFF),
    text_weak: rgb(0xE0E0E0),
    accent: rgb(0xFFD400),
    on_accent: rgb(0x000000),
    canvas: rgb(0x000000),
    sheet: rgb(0x000000),
    sheet_edge: rgb(0xFFFFFF),
    grid: rgb(0x4A4A4A),
    axis: rgb(0xD0B8FF),
    bone: rgb(0xCFE4FF),
    tip: rgb(0x5CFF8A),
    joint: rgb(0xFFD75E),
    mountain: rgb(0xFF6A57),
    valley: rgb(0x73AEFF),
    cut: rgb(0xD79BFF),
    reference: rgb(0xB4B4B4),
    selected: rgb(0x3DFF7C),
    ok: rgb(0x5CFF8A),
    warning: rgb(0xFFC93D),
    error: rgb(0xFF8C7D),
    ..GRAPHITE
};

/// Tamaño de los textos y controles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiSize {
    Compact,
    #[default]
    Normal,
    Large,
}

impl UiSize {
    pub const ALL: [UiSize; 3] = [UiSize::Compact, UiSize::Normal, UiSize::Large];

    pub fn label(self) -> &'static str {
        match self {
            UiSize::Compact => "Compacto",
            UiSize::Normal => "Normal",
            UiSize::Large => "Grande",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            UiSize::Compact => "compact",
            UiSize::Normal => "normal",
            UiSize::Large => "large",
        }
    }

    pub fn from_key(key: &str) -> Option<UiSize> {
        UiSize::ALL.into_iter().find(|s| s.key() == key)
    }

    fn scale(self) -> f32 {
        match self {
            UiSize::Compact => 0.92,
            UiSize::Normal => 1.0,
            UiSize::Large => 1.2,
        }
    }
}

/// El tema en uso.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub struct ThemeRes {
    pub id: ThemeId,
    pub size: UiSize,
}

impl ThemeRes {
    pub fn palette(&self) -> &'static Palette {
        self.id.palette()
    }
}

/// Un color de la paleta para la escena de Bevy.
pub fn scene(color: Color32) -> Color {
    Color::srgb_u8(color.r(), color.g(), color.b())
}

fn slot() -> egui::Id {
    egui::Id::new("tema en uso")
}

/// La paleta con la que se está pintando.
pub fn of(ctx: &egui::Context) -> &'static Palette {
    ctx.data(|d| d.get_temp::<ThemeId>(slot())).unwrap_or_default().palette()
}

/// Las fuentes de egui más la de los iconos.
pub fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    fonts
}

/// Viste un contexto de egui con un tema.
pub fn apply(ctx: &egui::Context, theme: ThemeRes) {
    ctx.data_mut(|d| d.insert_temp(slot(), theme.id));
    ctx.set_style(style(theme.palette(), theme.size));
}

fn style(p: &Palette, size: UiSize) -> egui::Style {
    use egui::{FontFamily, FontId, TextStyle};
    let k = size.scale();
    let mut style = egui::Style { visuals: visuals(p), ..Default::default() };
    style.text_styles = [
        (TextStyle::Small, 10.5, FontFamily::Proportional),
        (TextStyle::Body, 13.0, FontFamily::Proportional),
        (TextStyle::Button, 13.0, FontFamily::Proportional),
        (TextStyle::Heading, 18.0, FontFamily::Proportional),
        (TextStyle::Monospace, 12.5, FontFamily::Monospace),
    ]
    .map(|(name, points, family)| (name, FontId::new(points * k, family)))
    .into();
    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(8.0, 6.0) * k;
    s.button_padding = egui::vec2(8.0, 4.0) * k;
    s.interact_size = egui::vec2(36.0, 24.0) * k;
    s.icon_width = 16.0 * k;
    s.menu_margin = egui::Margin::same(8);
    s.window_margin = egui::Margin::same(14);
    s.scroll = egui::style::ScrollStyle::thin();
    style.interaction.tooltip_delay = 0.35;
    style
}

fn visuals(p: &Palette) -> egui::Visuals {
    let mut v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let round = CornerRadius::same(5);
    let widget = |fill: Color32, line: Color32, text: Color32| egui::style::WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: Stroke::new(1.0_f32, line),
        corner_radius: round,
        fg_stroke: Stroke::new(1.0_f32, text),
        expansion: 0.0,
    };
    let w = &mut v.widgets;
    w.noninteractive = widget(p.panel, p.line, p.text);
    w.inactive = widget(p.control, Color32::TRANSPARENT, p.text);
    w.hovered = widget(p.control_hover, p.line, p.text);
    w.active = widget(p.control_hover, p.accent, p.text);
    w.open = widget(p.control_hover, p.line, p.text);
    v.weak_text_color = Some(p.text_weak);
    v.hyperlink_color = if p.dark { Palette::mix(p.accent, p.text, 0.5) } else { p.accent };
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.error;
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0_f32, p.on_accent);
    v.panel_fill = p.panel;
    v.window_fill = p.raised;
    v.window_stroke = Stroke::new(1.0_f32, p.line);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.faint_bg_color = Palette::mix(p.panel, p.control, 0.35);
    v.extreme_bg_color = Palette::mix(p.panel, p.canvas, 0.8);
    v.text_edit_bg_color = Some(v.extreme_bg_color);
    v.code_bg_color = p.control;
    v.striped = false;
    v.slider_trailing_fill = true;
    v
}

/// Aplica el tema al contexto de egui la primera vez y cada vez que cambia.
pub fn apply_to_ui(
    mut contexts: EguiContexts,
    theme: Res<ThemeRes>,
    mut applied: Local<Option<ThemeRes>>,
) -> Result {
    if *applied == Some(*theme) {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    if applied.is_none() {
        ctx.set_fonts(fonts());
    }
    apply(ctx, *theme);
    *applied = Some(*theme);
    Ok(())
}

/// Y a la escena: el fondo de la ventana y la hoja del patrón 2D.
pub fn apply_to_scene(
    theme: Res<ThemeRes>,
    mut background: ResMut<ClearColor>,
    sheets: Query<&MeshMaterial3d<StandardMaterial>, With<crate::app::EditorPaperSurface>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut applied: Local<Option<ThemeId>>,
) {
    if *applied == Some(theme.id) {
        return;
    }
    let p = theme.palette();
    background.0 = scene(p.canvas);
    for sheet in &sheets {
        if let Some(material) = materials.get_mut(&sheet.0) {
            material.base_color = scene(p.sheet);
            *applied = Some(theme.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Contraste WCAG 2 entre dos colores opacos.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let luminance = |c: Color32| {
            let l = egui::Rgba::from(c);
            0.2126 * l.r() + 0.7152 * l.g() + 0.0722 * l.b()
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// GARANTIZA que en todos los temas se puede leer (WCAG AA: 4,5 el texto, 3 lo gráfico).
    #[test]
    fn every_theme_is_readable() {
        for id in ThemeId::ALL {
            let p = id.palette();
            let text = [
                ("texto/panel", p.text, p.panel),
                ("texto/ventana", p.text, p.raised),
                ("texto/control", p.text, p.control),
                ("texto/encima", p.text, p.control_hover),
                ("suave/panel", p.text_weak, p.panel),
                ("suave/ventana", p.text_weak, p.raised),
                ("sobre acento", p.on_accent, p.accent),
                ("aviso", p.warning, p.panel),
                ("error", p.error, p.panel),
                ("bien", p.ok, p.panel),
            ];
            let marks = [
                ("montaña", p.mountain, p.sheet),
                ("valle", p.valley, p.sheet),
                ("corte", p.cut, p.sheet),
                ("referencia", p.reference, p.sheet),
                ("selección", p.selected, p.sheet),
                ("borde", p.sheet_edge, p.canvas),
                ("hueso", p.bone, p.canvas),
                ("punta", p.tip, p.canvas),
                ("articulación", p.joint, p.canvas),
                ("eje", p.axis, p.canvas),
            ];
            let checks = text.map(|t| (t, 4.5)).into_iter().chain(marks.map(|m| (m, 3.0)));
            for ((what, a, b), least) in checks {
                let c = contrast(a, b);
                assert!(c >= least, "{}: {what} {c:.2} < {least}", id.label());
            }
        }
        let p = ThemeId::HighContrast.palette();
        assert!(contrast(p.text_weak, p.panel) >= 7.0);
    }

    #[test]
    fn keys_go_and_come_back() {
        for id in ThemeId::ALL {
            assert_eq!(ThemeId::from_key(id.key()), Some(id));
        }
        for size in UiSize::ALL {
            assert_eq!(UiSize::from_key(size.key()), Some(size));
        }
        assert_eq!(ThemeId::from_key("otro"), None);
    }

    #[test]
    fn the_context_remembers_its_theme() {
        let ctx = egui::Context::default();
        assert_eq!(of(&ctx), ThemeId::Graphite.palette(), "sin vestir, el de por defecto");
        apply(&ctx, ThemeRes { id: ThemeId::Paper, size: UiSize::Large });
        assert_eq!(of(&ctx), ThemeId::Paper.palette());
        assert_eq!(ctx.style().visuals.panel_fill, ThemeId::Paper.palette().panel);
    }
}
