//! Apariencia del plegado 3D (cambio `color-y-sombreado-3d`): modos de color y sombreado del
//! papel, SEPARADOS del modelo.
//!
//! Principio rector del documento de investigación: «los colores explican el origami; no
//! sustituyen su geometría». Por eso:
//!
//! * [`RenderAppearance`] es un recurso de la APP (no de la sesión, no del documento): cambiarlo
//!   no marca nada como modificado y no viaja dentro del `.origami`. Vive en memoria; persistirlo
//!   como preferencia de la app queda pendiente.
//! * Todo lo de este módulo es PURO (sin ECS ni assets): del modelo (posiciones, normales,
//!   `face_flipped`, pila de capas) a colores. Los sistemas de Bevy que lo pintan viven en
//!   [`crate::appearance_render`].
//! * Cada modo se etiqueta como FÍSICO o ILUSTRATIVO ([`ViewMode::kind`]) y los colores jamás se
//!   usan para deducir el orden de las capas: el conteo de capas sale de la GEOMETRÍA.
//!
//! # Cómo se da un color distinto a cada lado del papel
//!
//! `StandardMaterial` tiene un solo `base_color`. En vez de un shader propio (no verificable en
//! WebGL2 sin pantalla) cada superficie se pinta con DOS entidades que comparten posiciones: una
//! con `cull_mode = Back` (enseña el lado hacia el que apunta la normal, el que da el devanado
//! antihorario) y otra con `cull_mode = Front` (enseña el lado opuesto). Cada una lleva sus
//! colores por vértice. La GPU decide qué lado ve la cámara — jamás el índice de la cara.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::{Color, Resource, Vec3};
use figure_protocol::FigureMesh;

use crate::layer_steps::{LayerSteps, StepBlend};
use crate::track_view::TrackPose;

/// Color propuesto para el anverso (guía §4.1: paleta propuesta, no un estándar).
pub const FRONT_COLOR: [u8; 3] = [0xE8, 0xDC, 0xC7];
/// Color propuesto para el reverso.
pub const BACK_COLOR: [u8; 3] = [0x6B, 0x8B, 0xA4];
/// Base neutra del modo «Orientación» (no distingue lados: eso es el otro modo).
pub const NEUTRAL_COLOR: [u8; 3] = [0xD4, 0xD4, 0xD4];
/// Luz ambiente inicial del modelo de Lambert (guía §4.2).
pub const AMBIENT: f32 = 0.35;
/// Luz difusa inicial.
pub const DIFFUSE: f32 = 0.65;
/// Opacidad por capa inicial de `overlay-alpha` (guía §10.2).
pub const ALPHA_PER_LAYER: f32 = 0.20;
/// Posición de la luz clave (la MISMA con la que `app::setup` coloca la `DirectionalLight`).
pub const LIGHT_POSITION: Vec3 = Vec3::new(4.0, 8.0, 4.0);

/// Dirección HACIA la luz, unitaria.
pub fn light_direction() -> Vec3 {
    LIGHT_POSITION.normalize()
}

/// Cómo se pinta el papel en 3D.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// El material de siempre (PBR con las luces de la escena).
    #[default]
    Natural,
    /// Dos tonos: anverso y reverso del papel.
    FrontBack,
    /// Luz difusa según la normal de cada cara (facetado).
    FaceOrientation,
    /// Un color por NÚMERO de capas de la región (el mismo por anverso y reverso).
    LayerColor,
    /// Mapa de densidad: cuántas capas hay en cada región (solo con la figura final).
    LayerDensity,
    /// Gris de transparencia acumulada por capas (solo con la figura final).
    LayerAlpha,
}

/// Qué clase de afirmación hace un modo (guía §12.3: «los modos se etiquetan»).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeKind {
    /// Refleja la geometría tal cual.
    Physical,
    /// Es una convención de dibujo: ayuda a leer, no mide.
    Illustrative,
}

impl ViewMode {
    /// Todos los modos, en el orden del selector.
    pub const ALL: [ViewMode; 6] = [
        ViewMode::Natural,
        ViewMode::FrontBack,
        ViewMode::FaceOrientation,
        ViewMode::LayerColor,
        ViewMode::LayerDensity,
        ViewMode::LayerAlpha,
    ];

    /// Los modos de capas que ofrece la vista 3D. «Número de capas por color» sigue en el código
    /// pero OCULTO: los programas de origami enseñan el papel plegado por transparencia o por sus
    /// dos caras, y no se encontró ninguno que coloree por número de capas.
    pub const LAYERS_OFFERED: [ViewMode; 2] = [ViewMode::LayerDensity, ViewMode::LayerAlpha];

    /// Nombre en el selector.
    pub fn label(self) -> &'static str {
        match self {
            ViewMode::Natural => "Papel natural",
            ViewMode::FrontBack => "Anverso / reverso",
            ViewMode::FaceOrientation => "Orientación de las caras",
            ViewMode::LayerColor => "Número de capas por color",
            ViewMode::LayerDensity => "Sombreado por capas",
            ViewMode::LayerAlpha => "Transparencia",
        }
    }

    /// Una línea que explica qué enseña.
    pub fn explanation(self) -> &'static str {
        match self {
            ViewMode::Natural => "El material de siempre, con las luces de la escena.",
            ViewMode::FrontBack => {
                "Dos tonos: el lado que ves es el anverso o el reverso del papel, según hacia \
                 dónde mire cada cara."
            }
            ViewMode::FaceOrientation => {
                "Cada cara se ilumina según su normal (luz difusa): lee el relieve como un \
                 diagrama facetado."
            }
            ViewMode::LayerColor => {
                "Un color por cada número de capas de papel que hay en la región (hasta ocho \
                 colores distintos; con más, rangos). Es el mismo por el anverso y por el \
                 reverso. Indica cuántas capas hay, no cuál está encima. Cada zona cambia de \
                 color cuando se completa el pliegue que le añade capas."
            }
            ViewMode::LayerDensity => {
                "Tono por número de capas de papel en cada región (más capas, más oscuro), con el \
                 color que elijas. Indica cuántas capas hay, no cuál está encima. Es exacto en \
                 cada estado plano y cada zona cambia al completarse el pliegue que le añade \
                 capas."
            }
            ViewMode::LayerAlpha => {
                "Gris que resulta de apilar n capas translúcidas sobre blanco. Indica cuántas \
                 capas hay, no cuál está encima."
            }
        }
    }

    /// Físico o ilustrativo.
    pub fn kind(self) -> ModeKind {
        match self {
            ViewMode::Natural
            | ViewMode::FrontBack
            | ViewMode::LayerColor
            | ViewMode::LayerDensity => ModeKind::Physical,
            ViewMode::FaceOrientation | ViewMode::LayerAlpha => ModeKind::Illustrative,
        }
    }

    /// Si necesita la figura final (la única malla que trae las capas).
    pub fn needs_figure(self) -> bool {
        matches!(self, ViewMode::LayerDensity | ViewMode::LayerAlpha)
    }

    /// Si pinta el papel de la pista con los datos de capas que se calculan bajo demanda
    /// (`layers_job`): «Número de capas por color» y «Sombreado por capas».
    pub fn needs_track_layers(self) -> bool {
        matches!(self, ViewMode::LayerColor | ViewMode::LayerDensity)
    }
}

/// Opacidad mínima del papel (hasta ahí se puede hacer translúcido: por debajo la hoja deja de
/// leerse como papel).
pub const MIN_PAPER_OPACITY: f32 = 0.25;

/// La opacidad acotada a `[MIN_PAPER_OPACITY, 1]`; un valor no finito es 1 (opaco).
pub fn clamp_opacity(opacity: f32) -> f32 {
    if opacity.is_finite() {
        opacity.clamp(MIN_PAPER_OPACITY, 1.0)
    } else {
        1.0
    }
}

/// ¿El papel se dibuja translúcido? Al 100 % no: el material es el de siempre.
pub fn is_translucent(opacity: f32) -> bool {
    clamp_opacity(opacity) < 1.0
}

/// Aplica la opacidad del papel a un material: translúcido = mezcla alfa (sin escribir
/// profundidad: el papel no se tapa a sí mismo y se ve lo que queda dentro); al 100 % se deja
/// EXACTAMENTE como estaba sin translucidez (`Opaque` y alfa 1), así que el render no cambia.
pub fn apply_opacity(material: &mut bevy::prelude::StandardMaterial, opacity: f32) {
    use bevy::color::Alpha;
    use bevy::prelude::AlphaMode;
    let opacity = clamp_opacity(opacity);
    material.base_color.set_alpha(opacity);
    material.alpha_mode =
        if is_translucent(opacity) { AlphaMode::Blend } else { AlphaMode::Opaque };
}

/// Los ajustes de apariencia. Recurso de la APP: no es del documento ni de la sesión.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct RenderAppearance {
    pub mode: ViewMode,
    /// Opacidad del papel, de [`MIN_PAPER_OPACITY`] a 1 (por defecto 1 = sin translucidez). Vale
    /// para todos los modos. ILUSTRATIVA: no mide nada, solo deja ver lo que hay dentro.
    pub paper_opacity: f32,
    /// «Textura de papel»: grano y fibra sutiles sobre el papel NATURAL (los modos de colores no la
    /// usan: sus colores son los de la leyenda). ILUSTRATIVA.
    pub paper_texture: bool,
    pub front_color: [u8; 3],
    pub back_color: [u8; 3],
    /// En «Anverso / reverso»: aplicar también la luz difusa para que se lea el relieve.
    pub shade_front_back: bool,
    pub ambient: f32,
    pub diffuse: f32,
    pub alpha_per_layer: f32,
    /// Color base de «Sombreado por capas»: de él salen el tono y la intensidad de la paleta de 5
    /// niveles (ver [`crate::layer_shading`]).
    pub layer_base: [u8; 3],
    /// El modo que había antes de encender «Sombrear por capas» (para devolverlo al apagarlo). Se
    /// maneja con [`RenderAppearance::set_layer_shading`]; es `pub` solo para poder construir el
    /// recurso con `..Default::default()`.
    pub shading_return: ViewMode,
}

impl Default for RenderAppearance {
    fn default() -> Self {
        Self {
            mode: ViewMode::default(),
            paper_opacity: 1.0,
            paper_texture: true,
            front_color: FRONT_COLOR,
            back_color: BACK_COLOR,
            shade_front_back: true,
            ambient: AMBIENT,
            diffuse: DIFFUSE,
            alpha_per_layer: ALPHA_PER_LAYER,
            layer_base: crate::layer_shading::DEFAULT_BASE,
            shading_return: ViewMode::Natural,
        }
    }
}

/// Si la vista 3D puede pintar los modos que cuentan capas: solo cuando la barra está al 100 %
/// sobre un plegado completo (ahí la malla ES la figura certificada y el conteo es válido).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayerSupport {
    /// La barra está al 100 % de una pista completa.
    Available,
    /// No hay plegado completo de este patrón (o todavía se calcula).
    #[default]
    NeedsCompleteFold,
    /// Hay plegado completo, pero la barra no está al 100 %.
    NeedsBarAtEnd,
    /// El modo de capas elegido espera los datos de capas de la pista, que se calculan en segundo
    /// plano (la barra ya funciona y el papel se ve en modo básico entretanto).
    Calculating,
}

impl RenderAppearance {
    /// La apariencia con la que ARRANCA la app: la de siempre pero con «Sombrear por capas»
    /// elegido (un marcado de capas por defecto). Mientras no hay plegado completo se pinta el
    /// natural ([`RenderAppearance::effective_mode`]) y el sombreado entra solo en cuanto la
    /// pista está lista. Es una ELECCIÓN inicial: si el usuario la apaga, nada la vuelve a
    /// encender (el recurso es de la app, igual que el resto de ajustes de aspecto: no se guarda
    /// en el archivo ni entre ejecuciones). `Default` sigue siendo el neutro (natural).
    pub fn at_startup() -> Self {
        let mut app = Self::default();
        app.set_layer_shading(true);
        app
    }

    /// ¿Está encendido «Sombrear por capas» (el modo «Sombreado por capas»)?
    pub fn layer_shading(&self) -> bool {
        self.mode == ViewMode::LayerDensity
    }

    /// El interruptor «Sombrear por capas»: encenderlo elige «Sombreado por capas» y recuerda el
    /// modo anterior; apagarlo lo devuelve (o el natural si no había otro).
    pub fn set_layer_shading(&mut self, on: bool) {
        match (on, self.layer_shading()) {
            (true, false) => {
                self.shading_return = self.mode;
                self.mode = ViewMode::LayerDensity;
            }
            (false, true) => self.mode = self.shading_return,
            _ => {}
        }
    }

    /// Por qué `mode` no se puede usar ahora (`None` = disponible).
    pub fn unavailable_reason(mode: ViewMode, support: LayerSupport) -> Option<&'static str> {
        // «Capas por color» y «Sombreado por capas» pintan el papel de la pista en todo el recorrido
        // (la primera con la capa FINAL de cada cara, la segunda con la política de
        // [`crate::layer_shading`]): solo piden que la pista gobierne, no la barra al 100 %.
        if matches!(mode, ViewMode::LayerColor | ViewMode::LayerDensity) {
            let why = if mode == ViewMode::LayerColor {
                "Necesita el plegado completo del patrón, que ahora no está disponible: de él \
                 sale qué capa es cada cara."
            } else {
                "Necesita el plegado completo del patrón, que ahora no está disponible: de él \
                 sale cuántas capas hay en cada región."
            };
            return match support {
                LayerSupport::NeedsCompleteFold => Some(why),
                LayerSupport::Calculating => Some("Calculando capas…"),
                LayerSupport::Available | LayerSupport::NeedsBarAtEnd => None,
            };
        }
        if !mode.needs_figure() {
            return None;
        }
        match support {
            LayerSupport::Available => None,
            LayerSupport::NeedsCompleteFold => Some(
                "Necesita el plegado completo del patrón, que ahora no está disponible: solo con \
                 la figura final se sabe cuántas capas hay en cada región.",
            ),
            LayerSupport::NeedsBarAtEnd => Some(
                "Lleva la barra de plegado al 100 %: solo con la figura final se sabe cuántas \
                 capas hay en cada región.",
            ),
            LayerSupport::Calculating => Some("Calculando capas…"),
        }
    }

    /// El modo que de verdad se pinta: si el elegido no está disponible, el natural (la elección
    /// del usuario se conserva, pero no se pinta nada engañoso).
    pub fn effective_mode(&self, support: LayerSupport) -> ViewMode {
        if Self::unavailable_reason(self.mode, support).is_some() {
            ViewMode::Natural
        } else {
            self.mode
        }
    }
}

/// Intensidad de Lambert, `clamp(ambiente + difuso · max(0, n·l), 0, 1)` (guía §4.2). Depende de
/// la NORMAL, nunca del índice de la cara.
pub fn lambert(normal: Vec3, light: Vec3, ambient: f32, diffuse: f32) -> f32 {
    (ambient + diffuse * normal.dot(light).max(0.0)).clamp(0.0, 1.0)
}

/// Gris (0..=255) de `layers` capas negras de opacidad `alpha` sobre blanco:
/// `round(255 · (1 − α)^n)` (guía §5.1). `alpha` se acota a [0, 1].
pub fn gray_for_layers(layers: u32, alpha: f32) -> u8 {
    let a = f64::from(alpha.clamp(0.0, 1.0));
    let n = i32::try_from(layers).unwrap_or(i32::MAX);
    (255.0 * (1.0 - a).powi(n)).round() as u8
}

/// Cuántos colores distintos tiene la paleta de capas.
pub const LAYER_COLORS: usize = 8;

/// Color de una región cuya capa no se conoce (neutro: no es ninguna capa).
pub const UNKNOWN_LAYER_COLOR: [u8; 3] = [0x8C, 0x8C, 0x8C];

/// Paleta categórica del número de capas, de MENOS a MÁS capas. Los tonos son los de Okabe-Ito
/// (pensados para que se distingan con daltonismo) más un azul marino, y van ORDENADOS por
/// luminosidad creciente: el orden se lee también sin ver el tono (más claro = más capas).
pub const LAYER_PALETTE: [[u8; 3]; LAYER_COLORS] = [
    [0x2B, 0x2B, 0x6E], // azul marino
    [0x00, 0x72, 0xB2], // azul
    [0xD5, 0x5E, 0x00], // bermellón
    [0x00, 0x9E, 0x73], // verde azulado
    [0xCC, 0x79, 0xA7], // púrpura rojizo
    [0x56, 0xB4, 0xE9], // celeste
    [0xE6, 0x9F, 0x00], // naranja
    [0xF0, 0xE4, 0x42], // amarillo
];

/// Qué color de la paleta le toca a una región con `layer` capas (`layer` = su número de capas) de
/// una figura con `max` capas como máximo: con `max <= 8` cada número tiene el suyo (1 capa es
/// siempre el primero); con más, los números se AGRUPAN en rangos contiguos y la leyenda lo dice.
pub fn layer_bin(layer: u32, max: u32) -> usize {
    if max == 0 {
        return 0;
    }
    let index = layer.clamp(1, max) - 1;
    if max as usize <= LAYER_COLORS {
        index as usize
    } else {
        (u64::from(index) * LAYER_COLORS as u64 / u64::from(max)) as usize
    }
}

/// El color (sRGB) de una región con `layer` capas; `0` = sin dato (gris neutro).
pub fn layer_color(layer: u32, max: u32) -> [u8; 3] {
    if layer == 0 {
        UNKNOWN_LAYER_COLOR
    } else {
        LAYER_PALETTE[layer_bin(layer, max)]
    }
}

/// La leyenda del modo «Número de capas por color»: de menos a más capas, con el máximo real. Si
/// hay más números de capas que colores, cada entrada es un RANGO («9–12 capas») y se dice sin
/// fingir precisión.
pub fn layer_legend(max: u32) -> Vec<LegendEntry> {
    // Los rangos de números de capas que comparten cada color de la paleta.
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for layer in 1..=max {
        let bin = layer_bin(layer, max);
        match ranges.get_mut(bin) {
            Some(range) => range.1 = layer,
            None => ranges.push((layer, layer)),
        }
    }
    ranges
        .iter()
        .enumerate()
        .map(|(bin, &(from, to))| {
            let label =
                if from == to { layers_label(from) } else { format!("{from}–{to} capas") };
            LegendEntry { color: LAYER_PALETTE[bin], label }
        })
        .collect()
}

/// Color de vértice (lineal, como espera Bevy) de un tono sRGB multiplicado por `intensity`.
pub fn vertex_color(srgb: [u8; 3], intensity: f32) -> [f32; 4] {
    let lin = Color::srgb_u8(srgb[0], srgb[1], srgb[2]).to_linear();
    [lin.red * intensity, lin.green * intensity, lin.blue * intensity, 1.0]
}

/// Los dos colores de una cara: `[0]` para el lado que enseña la superficie de culling
/// `Back` (el de la normal `n`), `[1]` para el opuesto (`-n`).
///
/// `flipped`: la cara está boca abajo en el estado plano (el reverso del papel es el que
/// mira hacia donde apunta `n`). `layers`/`max_layers`: capas de su región (solo los modos de
/// capas los miran).
pub fn face_colors(
    app: &RenderAppearance,
    mode: ViewMode,
    normal: Vec3,
    flipped: bool,
    layers: u32,
    max_layers: u32,
) -> [[f32; 4]; 2] {
    let light = light_direction();
    let lit = |n: Vec3| lambert(n, light, app.ambient, app.diffuse);
    match mode {
        ViewMode::Natural => [[1.0; 4]; 2],
        ViewMode::FrontBack => {
            let (toward_n, away) = if flipped {
                (app.back_color, app.front_color)
            } else {
                (app.front_color, app.back_color)
            };
            let (k0, k1) =
                if app.shade_front_back { (lit(normal), lit(-normal)) } else { (1.0, 1.0) };
            [vertex_color(toward_n, k0), vertex_color(away, k1)]
        }
        ViewMode::FaceOrientation => {
            [vertex_color(NEUTRAL_COLOR, lit(normal)), vertex_color(NEUTRAL_COLOR, lit(-normal))]
        }
        ViewMode::LayerColor => {
            let c = vertex_color(layer_color(layers, max_layers), 1.0);
            [c, c]
        }
        // Poco habitual (los sistemas pintan la densidad con una tabla ya hecha): aquí se hace la
        // tabla para este color y se consulta.
        ViewMode::LayerDensity => {
            let lut = crate::layer_shading::DensityLut::new(app.layer_base);
            crate::layer_shading::density_face_colors(&lut, layers as f32, normal)
        }
        ViewMode::LayerAlpha => {
            let g = gray_for_layers(layers, app.alpha_per_layer);
            let c = vertex_color([g, g, g], 1.0);
            [c, c]
        }
    }
}

/// La tabla de color de «Sombreado por capas» (solo en ese modo): se hace UNA vez por pasada.
fn density_lut(app: &RenderAppearance, mode: ViewMode) -> Option<crate::layer_shading::DensityLut> {
    (mode == ViewMode::LayerDensity).then(|| crate::layer_shading::DensityLut::new(app.layer_base))
}

/// [`face_colors`], consultando la tabla ya hecha en la densidad en vez de rehacerla por cara.
fn colors_of(
    app: &RenderAppearance,
    lut: Option<&crate::layer_shading::DensityLut>,
    mode: ViewMode,
    normal: Vec3,
    flipped: bool,
    layers: u32,
    max_layers: u32,
) -> [[f32; 4]; 2] {
    match lut {
        Some(lut) => crate::layer_shading::density_face_colors(lut, layers as f32, normal),
        None => face_colors(app, mode, normal, flipped, layers, max_layers),
    }
}

/// Buffers de las dos superficies de un mismo papel (sombreado plano: tres vértices por
/// triángulo). Posiciones, normales e índices son comunes; los colores se reparten por lado.
#[derive(Debug, Default, PartialEq)]
pub struct SideBuffers {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    /// Colores de la superficie `Back`-culled (lado de la normal).
    pub colors_toward: Vec<[f32; 4]>,
    /// Colores de la superficie `Front`-culled (lado opuesto).
    pub colors_away: Vec<[f32; 4]>,
}

/// Buffers del papel animado a partir de la malla que ya escriben el modelo rígido y la física
/// (posiciones y normales por vértice, tres seguidos por triángulo). El devanado de cada triángulo
/// es el de la cara del patrón (antihorario visto desde el anverso), así que no hay `flipped`.
///
/// `steps`: los escalones de capas de la pista y la mezcla de la barra, para el modo «Número de
/// capas por color»; sin ellos (o con un triángulo de más) esa cara sale en gris neutro.
pub fn paper_side_buffers(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    app: &RenderAppearance,
    mode: ViewMode,
    steps: Option<(&LayerSteps, StepBlend)>,
) -> SideBuffers {
    let mut out = SideBuffers::default();
    paper_side_colors_into(&mut out.colors_toward, &mut out.colors_away, normals, app, mode, steps);
    let n = out.colors_toward.len();
    out.positions = positions[..n.min(positions.len())].to_vec();
    out.normals = normals[..n.min(normals.len())].to_vec();
    out.indices = (0..n as u32).collect();
    out
}

/// El color de «Número de capas por color» del triángulo `tri` con la mezcla `blend`: el de la
/// leyenda de la cuenta del escalón de partida y, dentro de la ventana, su mezcla con el del
/// escalón de llegada en sRGB lineal. Igual por los dos lados.
fn step_pair_colors(steps: &LayerSteps, blend: StepBlend, tri: usize) -> [[f32; 4]; 2] {
    let (from, to, weight) = steps.pair(tri, blend);
    let max = steps.max();
    let a = vertex_color(layer_color(from, max), 1.0);
    let color = if weight <= 0.0 || from == to {
        a
    } else {
        let b = vertex_color(layer_color(to, max), 1.0);
        if weight >= 1.0 {
            b
        } else {
            [
                a[0] + (b[0] - a[0]) * weight,
                a[1] + (b[1] - a[1]) * weight,
                a[2] + (b[2] - a[2]) * weight,
                1.0,
            ]
        }
    };
    [color, color]
}

/// Solo los COLORES de [`paper_side_buffers`], escritos en `toward` y `away` (se vacían y se
/// rellenan reusando su capacidad): las posiciones, normales e índices de la malla de los lados
/// son los mismos que los del papel, así que no hace falta copiarlos para recolorear. Un color
/// por vértice (tres por triángulo), en el orden de `normals`.
pub fn paper_side_colors_into(
    toward: &mut Vec<[f32; 4]>,
    away: &mut Vec<[f32; 4]>,
    normals: &[[f32; 3]],
    app: &RenderAppearance,
    mode: ViewMode,
    steps: Option<(&LayerSteps, StepBlend)>,
) {
    toward.clear();
    away.clear();
    toward.reserve(normals.len());
    away.reserve(normals.len());
    let lut = density_lut(app, mode);
    for (tri, n) in normals.chunks_exact(3).enumerate() {
        // La luz, en cada ESQUINA: con la de una sola para todo el triángulo, las aristas internas
        // de la malla se veían como pliegues que no están en el patrón.
        for corner in n {
            let [color_toward, color_away] = match (mode, steps) {
                (ViewMode::LayerColor, Some((steps, blend))) => step_pair_colors(steps, blend, tri),
                _ => {
                    let layer = if mode == ViewMode::LayerColor { 0 } else { 1 };
                    colors_of(app, lut.as_ref(), mode, Vec3::from(*corner), false, layer, 1)
                }
            };
            toward.push(color_toward);
            away.push(color_away);
        }
    }
}

/// Capas de papel en la región de cada triángulo de `mesh` (alineado con `mesh.triangles`).
///
/// El motor triangula CADA celda una sola vez y replica esa triangulación en todas las capas de
/// su pila (`flat_figure::zfield`), así que los triángulos con la misma terna de PUNTOS son la
/// pila de una región. Se cuentan CARAS distintas — no triángulos —, de modo que una cara
/// subdividida en la malla cuenta una vez. Es un dato geométrico: no dice qué capa está encima.
pub fn layer_counts(mesh: &FigureMesh) -> Vec<u32> {
    let key_of = |tri: &[u32; 4]| -> Option<[u32; 3]> {
        let mut k = [0_u32; 3];
        for (slot, &n) in k.iter_mut().zip(&tri[1..]) {
            *slot = mesh.nodes.get(n as usize)?[0];
        }
        k.sort_unstable();
        Some(k)
    };
    let mut stacks: BTreeMap<[u32; 3], BTreeSet<u32>> = BTreeMap::new();
    for tri in &mesh.triangles {
        if let Some(k) = key_of(tri) {
            stacks.entry(k).or_default().insert(tri[0]);
        }
    }
    mesh.triangles
        .iter()
        .map(|tri| {
            key_of(tri).and_then(|k| stacks.get(&k)).map_or(1, |faces| faces.len().max(1) as u32)
        })
        .collect()
}

/// Posición de render del nodo `node` de la figura (índice en `mesh.nodes`), si existe: la `z` es
/// `k·grosor` y el punto pasa por la MISMA conversión que la pista ([`TrackPose::render`]), así
/// que la figura coincide con el último fotograma de la barra.
fn figure_point(mesh: &FigureMesh, node: u32, pose: &TrackPose) -> Option<Vec3> {
    let [point, k] = *mesh.nodes.get(node as usize)?;
    let [x, y] = *mesh.points.get(point as usize)?;
    Some(pose.render([x, y, f64::from(k) * mesh.thickness]))
}

/// Buffers de la figura final con los colores de `mode`, y el máximo real de capas. Un triángulo
/// con un nodo fuera de rango se OMITE (la malla viene de un cable).
pub fn figure_side_buffers(
    mesh: &FigureMesh,
    pose: &TrackPose,
    app: &RenderAppearance,
    mode: ViewMode,
) -> (SideBuffers, u32) {
    let counts = layer_counts(mesh);
    let max_layers = counts.iter().copied().max().unwrap_or(1);
    let mut out = SideBuffers::default();
    let lut = density_lut(app, mode);
    for (tri, &layers) in mesh.triangles.iter().zip(&counts) {
        let corners = [tri[1], tri[2], tri[3]];
        let Some(p) =
            corners.map(|n| figure_point(mesh, n, pose)).into_iter().collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        let flipped = mesh.face_flipped.get(tri[0] as usize).copied().unwrap_or(false);
        let [toward, away] =
            colors_of(app, lut.as_ref(), mode, normal, flipped, layers, max_layers);
        for pos in &p {
            out.indices.push(out.positions.len() as u32);
            out.positions.push(pos.to_array());
            out.normals.push(normal.to_array());
            out.colors_toward.push(toward);
            out.colors_away.push(away);
        }
    }
    (out, max_layers)
}

/// Una muestra de la leyenda: color (sRGB) y texto con unidades.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegendEntry {
    pub color: [u8; 3],
    pub label: String,
}

/// «1 capa» / «n capas».
fn layers_label(n: u32) -> String {
    if n == 1 {
        "1 capa".to_owned()
    } else {
        format!("{n} capas")
    }
}

/// Color sRGB que se ve al pintar `srgb` con intensidad `k` (sin mapa de tonos).
fn shaded_srgb(srgb: [u8; 3], k: f32) -> [u8; 3] {
    let [r, g, b, _] = vertex_color(srgb, k);
    use bevy::color::ColorToPacked;
    bevy::color::Srgba::from(bevy::color::LinearRgba::new(r, g, b, 1.0)).to_u8_array_no_alpha()
}

/// La leyenda de `mode`, con los MISMOS colores que se pintan. En los modos de capas, `max_layers`
/// es el máximo real de la figura (sin él no hay leyenda: no se inventa una escala).
pub fn legend(app: &RenderAppearance, mode: ViewMode, max_layers: Option<u32>) -> Vec<LegendEntry> {
    let entry = |color, label: String| LegendEntry { color, label };
    match mode {
        ViewMode::Natural => Vec::new(),
        ViewMode::FrontBack => vec![
            entry(app.front_color, "Anverso".to_owned()),
            entry(app.back_color, "Reverso".to_owned()),
        ],
        ViewMode::FaceOrientation => [0.0_f32, 1.0 / 3.0, 2.0 / 3.0, 1.0]
            .into_iter()
            .map(|t| {
                let k = (app.ambient + app.diffuse * t).clamp(0.0, 1.0);
                let label = match t {
                    0.0 => format!("Sin luz directa: {:.0} %", k * 100.0),
                    1.0 => format!("De cara a la luz: {:.0} %", k * 100.0),
                    _ => format!("{:.0} %", k * 100.0),
                };
                entry(shaded_srgb(NEUTRAL_COLOR, k), label)
            })
            .collect(),
        ViewMode::LayerColor => max_layers.map_or_else(Vec::new, layer_legend),
        ViewMode::LayerDensity => {
            let Some(max) = max_layers else { return Vec::new() };
            let palette = crate::layer_shading::layer_palette(app.layer_base);
            (1..=max.min(palette.len() as u32))
                .map(|n| {
                    let label = if n as usize == palette.len() && max > n {
                        format!("{n} o más capas")
                    } else {
                        layers_label(n)
                    };
                    entry(palette[n as usize - 1], label)
                })
                .collect()
        }
        ViewMode::LayerAlpha => {
            let Some(max) = max_layers else { return Vec::new() };
            (1..=max.min(6))
                .map(|n| {
                    let g = gray_for_layers(n, app.alpha_per_layer);
                    entry([g, g, g], format!("{} → #{g:02X}{g:02X}{g:02X}", layers_label(n)))
                })
                .collect()
        }
    }
}

/// Trozos de una línea discontinua de `a` a `b`: `dash` de longitud trazada y `gap` en blanco,
/// empezando y terminando con trazo (accesibilidad: el valle se distingue sin depender del
/// color, guía §3.4).
pub fn dash_segments(a: Vec3, b: Vec3, dash: f32, gap: f32) -> Vec<(Vec3, Vec3)> {
    let len = a.distance(b);
    if !(len.is_finite() && dash > 0.0 && gap >= 0.0) || len <= dash {
        return vec![(a, b)];
    }
    let dir = (b - a) / len;
    let mut out = Vec::new();
    let mut t = 0.0;
    while t < len {
        let end = (t + dash).min(len);
        out.push((a + dir * t, a + dir * end));
        t = end + gap;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::generators;
    use figure_protocol::{run_job, FigureRequest, FigureVerdict, MeshStats, PROTOCOL};

    fn lin(c: [u8; 3]) -> [f32; 4] {
        vertex_color(c, 1.0)
    }

    /// Igualdad de colores con la tolerancia del redondeo de f32.
    fn close(a: [f32; 4], b: [f32; 4]) {
        for i in 0..4 {
            assert!((a[i] - b[i]).abs() < 1e-5, "{a:?} != {b:?}");
        }
    }

    /// Una figura a mano: cada triángulo `(cara, punto, punto, punto)` a la altura k dada.
    /// Los nodos son `(punto, k)` con `k` = cara, así que dos caras sobre los mismos puntos son
    /// dos capas.
    fn stacked(tris: &[(u32, [u32; 3])], flipped: Vec<bool>) -> FigureMesh {
        let mut nodes = Vec::new();
        let mut triangles = Vec::new();
        for &(face, pts) in tris {
            let mut ids = [0_u32; 3];
            for (slot, p) in ids.iter_mut().zip(pts) {
                *slot = nodes.len() as u32;
                nodes.push([p, face]);
            }
            triangles.push([face, ids[0], ids[1], ids[2]]);
        }
        FigureMesh {
            thickness: 0.1,
            points: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]],
            nodes,
            triangles,
            face_flipped: flipped,
            notes: vec![],
            stats: MeshStats::default(),
            bar_strain: None,
        }
    }

    fn real_figure(doc: editor_core::document::EditorDocument) -> FigureMesh {
        let cp = doc.to_crease_pattern().unwrap();
        let req = FigureRequest { protocol: PROTOCOL, job: 1, cp, work_cap: None, thickness: None };
        match run_job(&req, |_, _| {}, || true).unwrap().verdict {
            FigureVerdict::Figure(m) => *m,
            other => panic!("debe dar figura: {other:?}"),
        }
    }

    /// GARANTIZA (C11): la intensidad depende SOLO de la normal: de cara a la luz vale
    /// ambiente + difuso (1.0), de espaldas vale el ambiente, y es monótona entre medias.
    #[test]
    fn lambert_depends_on_the_normal_only() {
        let l = light_direction();
        assert!((lambert(l, l, AMBIENT, DIFFUSE) - 1.0).abs() < 1e-6);
        assert!((lambert(-l, l, AMBIENT, DIFFUSE) - AMBIENT).abs() < 1e-6);
        let perp = l.any_orthonormal_vector();
        assert!((lambert(perp, l, AMBIENT, DIFFUSE) - AMBIENT).abs() < 1e-6);
        let tilted = (l + perp).normalize();
        let k = lambert(tilted, l, AMBIENT, DIFFUSE);
        assert!(k > AMBIENT && k < 1.0, "k = {k}");
        // Y se acota a [0, 1] aunque los parámetros se pasen de rosca.
        assert_eq!(lambert(l, l, 0.9, 0.9), 1.0);
    }

    /// GARANTIZA (C05, guía §5.1): la tabla de grises con α = 0,20 y la cota de α.
    #[test]
    fn gray_for_layers_matches_the_guide_table() {
        let got: Vec<u8> = (0..=5).map(|n| gray_for_layers(n, 0.20)).collect();
        assert_eq!(got, vec![255, 204, 163, 131, 104, 84]);
        assert_eq!(gray_for_layers(3, 0.0), 255);
        assert_eq!(gray_for_layers(1, 1.0), 0);
        assert_eq!(gray_for_layers(2, 7.0), 0, "alfa fuera de rango se acota");
    }

    /// GARANTIZA: «Sombreado por capas» se pinta con la paleta del color base ELEGIDO (otro color =
    /// otros tonos), con el nivel que corresponde a las capas reales de la región, y el color
    /// por defecto es el azul de la referencia.
    #[test]
    fn density_uses_the_palette_of_the_chosen_base_color() {
        use crate::layer_shading::{density_face_colors, DensityLut, DEFAULT_BASE};
        assert_eq!(RenderAppearance::default().layer_base, DEFAULT_BASE);
        let red = RenderAppearance { layer_base: [0xD0, 0x30, 0x30], ..Default::default() };
        let d = face_colors(&red, ViewMode::LayerDensity, Vec3::Y, false, 3, 6);
        assert_eq!(d, density_face_colors(&DensityLut::new(red.layer_base), 3.0, Vec3::Y));
        let blue =
            face_colors(&RenderAppearance::default(), ViewMode::LayerDensity, Vec3::Y, false, 3, 6);
        assert_ne!(d[0], blue[0], "otro color base, otro tono");
        let one = face_colors(&red, ViewMode::LayerDensity, Vec3::Y, false, 1, 6);
        assert!(one[0][0] > d[0][0], "1 capa es más claro que 3");
    }

    /// GARANTIZA: el interruptor «Sombrear por capas» enciende «Sombreado por capas», apagarlo
    /// devuelve el modo que había antes (o el natural), y encenderlo dos veces no pierde ese modo.
    #[test]
    fn the_layer_shading_switch_remembers_the_previous_mode() {
        let mut app = RenderAppearance { mode: ViewMode::FrontBack, ..Default::default() };
        assert!(!app.layer_shading());
        app.set_layer_shading(true);
        assert!(app.layer_shading() && app.mode == ViewMode::LayerDensity);
        app.set_layer_shading(true);
        app.set_layer_shading(false);
        assert_eq!(app.mode, ViewMode::FrontBack, "vuelve al modo de antes");
        let mut app = RenderAppearance { mode: ViewMode::LayerDensity, ..Default::default() };
        app.set_layer_shading(false);
        assert_eq!(app.mode, ViewMode::Natural, "sin modo anterior: el natural");
    }

    /// GARANTIZA: la app ARRANCA con «Sombrear por capas» elegido; mientras no hay plegado completo
    /// se pinta el natural (sin engañar) y con el plegado listo se pinta el sombreado solo; si el
    /// usuario lo apaga, ningún cambio de disponibilidad lo vuelve a encender.
    #[test]
    fn the_app_starts_shading_by_layers_and_respects_the_users_switch_off() {
        use LayerSupport::{Available, NeedsBarAtEnd, NeedsCompleteFold};
        let mut app = RenderAppearance::at_startup();
        assert!(app.layer_shading(), "elegido al arrancar");
        assert_eq!(app.shading_return, ViewMode::Natural, "al apagarlo vuelve al natural");
        assert_eq!(app.effective_mode(NeedsCompleteFold), ViewMode::Natural, "pista sin lista");
        assert_eq!(app.effective_mode(NeedsBarAtEnd), ViewMode::LayerDensity);
        assert_eq!(app.effective_mode(Available), ViewMode::LayerDensity, "listo: se activa solo");
        // El resto, como siempre.
        let neutral = RenderAppearance::default();
        assert_eq!(RenderAppearance { mode: neutral.mode, ..app.clone() }, neutral);
        // El usuario lo apaga: se queda apagado pase lo que pase con la pista.
        app.set_layer_shading(false);
        assert_eq!(app.mode, ViewMode::Natural);
        for support in [NeedsCompleteFold, NeedsBarAtEnd, Available, Available] {
            assert_eq!(app.effective_mode(support), ViewMode::Natural, "{support:?}");
            assert!(!app.layer_shading());
        }
    }

    /// GARANTIZA, sobre la figura final: cada región toma su tono de sus capas reales (1, 2 y 3
    /// caras apiladas), de más claro a más oscuro, y el máximo es el real.
    #[test]
    fn figure_density_follows_the_real_stack_of_each_region() {
        // Región {0,1,2}: 3 caras; región {1,3,2}: 2 caras; región {0,1,3}: 1 cara.
        let m = stacked(
            &[
                (0, [0, 1, 2]),
                (1, [0, 1, 2]),
                (2, [0, 1, 2]),
                (3, [1, 3, 2]),
                (4, [1, 3, 2]),
                (5, [0, 1, 3]),
            ],
            vec![false; 6],
        );
        let app = RenderAppearance::default();
        let (b, max) = figure_side_buffers(&m, &pose(), &app, ViewMode::LayerDensity);
        assert_eq!(max, 3);
        let tone = |tri: usize| b.colors_toward[3 * tri][0];
        assert_eq!(tone(0), tone(1));
        assert_eq!(tone(3), tone(4));
        assert!(tone(5) > tone(3) && tone(3) > tone(0), "1 capa > 2 capas > 3 capas en claridad");
    }

    /// GARANTIZA (C10): el color del lado depende de la orientación REAL: invertir la normal
    /// intercambia los lados, y `flipped` intercambia anverso y reverso. Sin sombreado, el color
    /// es EXACTAMENTE el de la paleta.
    #[test]
    fn front_back_follows_orientation_not_index() {
        let app = RenderAppearance { shade_front_back: false, ..RenderAppearance::default() };
        let up = Vec3::Y;
        let a = face_colors(&app, ViewMode::FrontBack, up, false, 1, 1);
        assert_eq!(a[0], lin(FRONT_COLOR), "el lado de la normal es el anverso");
        assert_eq!(a[1], lin(BACK_COLOR));
        let b = face_colors(&app, ViewMode::FrontBack, up, true, 1, 1);
        assert_eq!(b[0], lin(BACK_COLOR), "una cara boca abajo enseña el reverso hacia arriba");
        assert_eq!(b[1], lin(FRONT_COLOR));
        // La misma cara con la normal invertida: los lados se intercambian.
        let c = face_colors(&app, ViewMode::FrontBack, -up, true, 1, 1);
        assert_eq!(c, b, "sin sombreado la normal no cambia el color de cada lado");
    }

    /// GARANTIZA: con sombreado, el lado `n` se ilumina con `n` y el opuesto con `-n`.
    #[test]
    fn the_opposite_side_is_lit_with_the_opposite_normal() {
        let app = RenderAppearance::default();
        let l = light_direction();
        let [toward, away] = face_colors(&app, ViewMode::FrontBack, l, false, 1, 1);
        close(toward, vertex_color(FRONT_COLOR, 1.0));
        close(away, vertex_color(BACK_COLOR, AMBIENT));
        let [t2, a2] = face_colors(&app, ViewMode::FaceOrientation, l, false, 1, 1);
        close(t2, vertex_color(NEUTRAL_COLOR, 1.0));
        close(a2, vertex_color(NEUTRAL_COLOR, AMBIENT));
    }

    /// GARANTIZA: los modos de capas colorean igual los dos lados, con la escala de su leyenda.
    #[test]
    fn layer_modes_paint_both_sides_alike() {
        let app = RenderAppearance::default();
        let c = face_colors(&app, ViewMode::LayerColor, Vec3::Y, false, 3, 6);
        assert_eq!(c[0], c[1]);
        let a = face_colors(&app, ViewMode::LayerAlpha, Vec3::Y, true, 3, 6);
        assert_eq!(a[0], a[1]);
        assert_eq!(a[0], lin([131, 131, 131]));
    }

    /// GARANTIZA (C06): una cara subdividida en dos triángulos cuenta UNA capa, y dos caras
    /// apiladas sobre los mismos puntos cuentan dos. Los grises del color no intervienen.
    #[test]
    fn counts_material_faces_not_mesh_triangles() {
        // Cara 0 partida en dos triángulos de la misma región; cara 1 apilada solo sobre el primero.
        let m = stacked(&[(0, [0, 1, 2]), (0, [1, 3, 2]), (1, [0, 1, 2])], vec![false, false]);
        assert_eq!(layer_counts(&m), vec![2, 1, 2]);
        // La terna en otro orden es la misma región.
        let m = stacked(&[(0, [0, 1, 2]), (1, [2, 0, 1])], vec![false, false]);
        assert_eq!(layer_counts(&m), vec![2, 2]);
    }

    /// GARANTIZA: sobre una figura REAL el máximo de capas por región es el `max_stack` que
    /// calculó el motor, en dos patrones distintos (la prueba de que la derivación es fiel).
    #[test]
    fn max_layers_equals_the_engine_max_stack() {
        for doc in [
            generators::waterbomb(3, 1.0).unwrap(),
            generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap(),
        ] {
            let m = real_figure(doc);
            let counts = layer_counts(&m);
            assert_eq!(counts.len(), m.triangles.len());
            let max = counts.iter().copied().max().unwrap();
            assert_eq!(max, m.stats.max_stack, "max_stack del motor");
            assert!(max >= 2, "un plegado plano apila");
        }
    }

    /// GARANTIZA: en la figura, `face_flipped` cambia qué color mira hacia arriba, y el modo de
    /// capas informa el máximo real.
    #[test]
    fn figure_buffers_use_the_flip_of_each_face() {
        let app = RenderAppearance { shade_front_back: false, ..RenderAppearance::default() };
        let m = stacked(&[(0, [0, 1, 2]), (1, [0, 1, 2])], vec![false, true]);
        let (b, max) = figure_side_buffers(&m, &pose(), &app, ViewMode::FrontBack);
        assert_eq!(max, 2);
        assert_eq!(b.positions.len(), 6);
        assert_eq!(b.indices, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(b.colors_toward[0], lin(FRONT_COLOR));
        assert_eq!(b.colors_away[0], lin(BACK_COLOR));
        assert_eq!(b.colors_toward[3], lin(BACK_COLOR), "la cara 1 está boca abajo");
        assert_eq!(b.colors_away[3], lin(FRONT_COLOR));
    }

    /// GARANTIZA: un triángulo con un nodo fuera de rango se omite sin entrar en pánico y deja
    /// los buffers alineados.
    #[test]
    fn figure_buffers_skip_out_of_range_triangles() {
        let mut m = stacked(&[(0, [0, 1, 2])], vec![false]);
        m.triangles.push([0, 0, 1, 99]);
        let (b, _) = figure_side_buffers(
            &m,
            &pose(),
            &RenderAppearance::default(),
            ViewMode::FaceOrientation,
        );
        assert_eq!(b.positions.len(), 3);
        assert_eq!(b.colors_toward.len(), 3);
        assert_eq!(b.colors_away.len(), 3);
    }

    /// GARANTIZA (C11): el papel animado reparte colores por la normal de su triángulo.
    #[test]
    fn paper_buffers_shade_each_triangle_by_its_normal() {
        let app = RenderAppearance::default();
        let l = light_direction();
        let pos = vec![[0.0; 3]; 6];
        let mut normals = vec![l.to_array(); 3];
        normals.extend(vec![(-l).to_array(); 3]);
        let b = paper_side_buffers(&pos, &normals, &app, ViewMode::FaceOrientation, None);
        close(b.colors_toward[0], vertex_color(NEUTRAL_COLOR, 1.0));
        close(b.colors_toward[3], vertex_color(NEUTRAL_COLOR, AMBIENT));
        assert_eq!(b.colors_away.len(), 6);
    }

    /// Un pose cualquiera (identidad práctica): la de una pista de un triángulo.
    fn pose() -> TrackPose {
        let track = engine::fold_track::FoldTrack {
            status: engine::fold_track::TrackStatus::Complete,
            metrics: Default::default(),
            diagonal: 1.0,
            paper: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            triangles: vec![[0, 1, 2]],
            tri_face: vec![0],
            frames: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            fold_t: vec![1.0],
            arc: vec![1.0],
            pen_offsets: vec![],
            pen_tris: vec![],
        };
        TrackPose::of(&track).unwrap()
    }

    /// GARANTIZA (C12): cambiar la apariencia no toca nada del modelo, y un modo que cuenta capas
    /// cae a «natural» salvo con la barra al 100 % sobre un plegado completo (pero el usuario lo
    /// conserva elegido), con el motivo que corresponde a cada caso.
    #[test]
    fn availability_and_fallback() {
        use LayerSupport::*;
        let app = RenderAppearance { mode: ViewMode::LayerDensity, ..RenderAppearance::default() };
        let why = |s| RenderAppearance::unavailable_reason(ViewMode::LayerDensity, s);
        assert!(why(Available).is_none());
        assert!(why(NeedsCompleteFold).unwrap().contains("plegado completo"));
        assert!(why(NeedsBarAtEnd).is_none(), "la densidad se ve también con la barra a medias");
        let alpha = |s| RenderAppearance::unavailable_reason(ViewMode::LayerAlpha, s);
        assert!(alpha(NeedsBarAtEnd).unwrap().contains("100 %"));
        assert_ne!(alpha(NeedsCompleteFold), alpha(NeedsBarAtEnd), "dos motivos distintos");
        for s in [Available, NeedsCompleteFold, NeedsBarAtEnd] {
            assert!(RenderAppearance::unavailable_reason(ViewMode::FrontBack, s).is_none());
            assert!(RenderAppearance::unavailable_reason(ViewMode::FaceOrientation, s).is_none());
        }
        assert_eq!(app.effective_mode(NeedsCompleteFold), ViewMode::Natural);
        assert_eq!(app.effective_mode(NeedsBarAtEnd), ViewMode::LayerDensity);
        assert_eq!(app.effective_mode(Available), ViewMode::LayerDensity);
        assert_eq!(app.mode, ViewMode::LayerDensity, "la elección se conserva");
    }

    /// GARANTIZA: la leyenda enseña los MISMOS colores que se pintan, con unidades «capas» y el
    /// máximo real; sin máximo (figura aún sin calcular) no inventa escala.
    #[test]
    fn the_legend_matches_what_is_painted() {
        let app = RenderAppearance::default();
        assert!(legend(&app, ViewMode::Natural, None).is_empty());
        let fb = legend(&app, ViewMode::FrontBack, None);
        assert_eq!(fb.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(), ["Anverso", "Reverso"]);
        assert_eq!((fb[0].color, fb[1].color), (FRONT_COLOR, BACK_COLOR));

        assert!(legend(&app, ViewMode::LayerDensity, None).is_empty());
        let d = legend(&app, ViewMode::LayerDensity, Some(4));
        let palette = crate::layer_shading::layer_palette(app.layer_base);
        assert_eq!(d.len(), 4);
        assert_eq!(d[0].label, "1 capa");
        assert_eq!(d[3].label, "4 capas");
        assert_eq!(d[3].color, palette[3], "los colores de la paleta, no otros");
        let big = legend(&app, ViewMode::LayerDensity, Some(40));
        assert_eq!(big.len(), 5, "la paleta tiene 5 niveles");
        assert_eq!(big.last().unwrap().label, "5 o más capas", "el último agrupa el resto");
        assert_eq!(big.last().unwrap().color, palette[4]);

        let a = legend(&app, ViewMode::LayerAlpha, Some(9));
        assert_eq!(a.len(), 6);
        assert_eq!(a[2].label, "3 capas → #838383");
        assert_eq!(a[2].color, [131, 131, 131]);

        let o = legend(&app, ViewMode::FaceOrientation, None);
        assert_eq!(o.len(), 4);
        assert!(o[0].color[0] < o[3].color[0], "de la sombra a la luz");
        assert_eq!(o[3].color, NEUTRAL_COLOR, "ambiente + difuso = 1 reproduce la base");
    }

    /// Luminancia relativa (Rec. 709 sobre sRGB lineal).
    fn luminance(c: [u8; 3]) -> f32 {
        let lin = Color::srgb_u8(c[0], c[1], c[2]).to_linear();
        0.2126 * lin.red + 0.7152 * lin.green + 0.0722 * lin.blue
    }

    /// GARANTIZA (legibilidad y daltonismo): la paleta de capas sube de luminosidad de abajo
    /// arriba (el orden se lee también en gris) y ningún par de colores se parece demasiado (no
    /// depende solo del tono).
    #[test]
    fn the_layer_palette_rises_in_lightness_and_keeps_colors_apart() {
        for w in LAYER_PALETTE.windows(2) {
            assert!(luminance(w[0]) < luminance(w[1]), "{w:?} no sube de luminosidad");
        }
        for (i, a) in LAYER_PALETTE.iter().enumerate() {
            for b in &LAYER_PALETTE[i + 1..] {
                let d: f32 = (0..3).map(|c| (f32::from(a[c]) - f32::from(b[c])).powi(2)).sum();
                assert!(d.sqrt() > 60.0, "{a:?} y {b:?} se parecen: {}", d.sqrt());
            }
        }
        assert!(!LAYER_PALETTE.contains(&UNKNOWN_LAYER_COLOR), "el gris de «sin dato» es de nadie");
    }

    /// GARANTIZA: con hasta 8 capas cada una tiene SU color (la capa 1 siempre el primero); con más
    /// se agrupan en rangos contiguos y crecientes que usan toda la paleta y se acotan al máximo.
    #[test]
    fn layers_get_their_own_color_or_a_contiguous_range() {
        for max in 1..=8 {
            for l in 1..=max {
                assert_eq!(layer_bin(l, max), (l - 1) as usize, "max {max}, capa {l}");
            }
        }
        let max = 20;
        let bins: Vec<usize> = (1..=max).map(|l| layer_bin(l, max)).collect();
        assert_eq!((bins[0], bins[19]), (0, LAYER_COLORS - 1));
        assert!(bins.windows(2).all(|w| w[0] <= w[1] && w[1] - w[0] <= 1), "{bins:?}");
        assert_eq!(bins.iter().collect::<std::collections::BTreeSet<_>>().len(), LAYER_COLORS);
        assert_eq!(layer_bin(99, max), LAYER_COLORS - 1, "se acota al máximo");
        assert_eq!(layer_bin(5, 0), 0, "sin máximo no revienta");
        assert_eq!(layer_color(0, max), UNKNOWN_LAYER_COLOR);
        assert_eq!(layer_color(1, max), LAYER_PALETTE[0]);
    }

    /// GARANTIZA: la leyenda de «Número de capas por color» habla de CUÁNTAS capas hay (nunca de
    /// «abajo» o «arriba»: el color es el mismo por los dos lados), cita el máximo real, lleva los
    /// mismos colores que se pintan y, con rangos, estos cubren de 1 al máximo sin huecos.
    #[test]
    fn the_layer_legend_counts_layers_and_is_honest_about_ranges() {
        let few = layer_legend(5);
        assert_eq!(few.len(), 5);
        let labels: Vec<&str> = few.iter().map(|e| e.label.as_str()).collect();
        assert_eq!(labels, ["1 capa", "2 capas", "3 capas", "4 capas", "5 capas"]);
        for (i, e) in few.iter().enumerate() {
            assert_eq!(e.color, layer_color(i as u32 + 1, 5));
        }
        assert_eq!(layer_legend(1)[0].label, "1 capa");
        assert!(layer_legend(0).is_empty());

        let many = layer_legend(20);
        assert_eq!(many.len(), LAYER_COLORS);
        assert!(many.iter().all(|e| !e.label.contains("abajo") && !e.label.contains("arriba")));
        assert!(many[0].label.starts_with("1–") && many[0].label.ends_with(" capas"));
        assert!(many[7].label.ends_with("–20 capas"), "{}", many[7].label);
        // Los rangos de las etiquetas son los de `layer_bin`: sin huecos ni solapes.
        let mut next = 1;
        for (b, e) in many.iter().enumerate() {
            let range: Vec<u32> = (1..=20).filter(|&l| layer_bin(l, 20) == b).collect();
            assert_eq!(range[0], next);
            next = range[range.len() - 1] + 1;
            let want = if range.len() == 1 {
                layers_label(range[0])
            } else {
                format!("{}–{} capas", range[0], range[range.len() - 1])
            };
            assert_eq!(e.label, want);
            assert_eq!(e.color, LAYER_PALETTE[b]);
        }
        assert_eq!(next, 21);
    }

    /// GARANTIZA: el modo distingue MÁS de cinco números de capas (hasta ocho colores distintos
    /// antes de agrupar) y el color depende solo del número de capas, no del lado que se mira.
    #[test]
    fn the_layer_count_color_tells_eight_levels_apart_and_is_the_same_on_both_sides() {
        let app = RenderAppearance::default();
        let colors: std::collections::BTreeSet<[u8; 3]> =
            (1..=8).map(|n| layer_color(n, 8)).collect();
        assert_eq!(colors.len(), 8, "ocho números de capas, ocho colores");
        for n in 1..=8 {
            for flipped in [false, true] {
                let toward = face_colors(&app, ViewMode::LayerColor, Vec3::Y, flipped, n, 8);
                let away = face_colors(&app, ViewMode::LayerColor, -Vec3::Y, flipped, n, 8);
                assert_eq!(toward[0], toward[1], "anverso y reverso iguales");
                assert_eq!(toward, away, "da igual hacia dónde mire la normal");
            }
        }
    }

    /// GARANTIZA: «Capas por color» colorea igual los dos lados (por capa, no por orientación), usa
    /// gris neutro sin dato, y el papel de la pista recibe el color de la capa de cada triángulo.
    #[test]
    fn layer_color_mode_paints_each_triangle_by_its_layer() {
        let app = RenderAppearance::default();
        let c = face_colors(&app, ViewMode::LayerColor, Vec3::Y, true, 3, 5);
        assert_eq!(c[0], c[1]);
        assert_eq!(c[0], lin(layer_color(3, 5)));
        let unknown = face_colors(&app, ViewMode::LayerColor, Vec3::Y, false, 0, 5);
        assert_eq!(unknown[0], lin(UNKNOWN_LAYER_COLOR));

        let pos = vec![[0.0; 3]; 6];
        let normals = vec![Vec3::Y.to_array(); 6];
        let steps =
            LayerSteps::new(vec![crate::layer_steps::LayerStep { u: 1.0, counts: vec![2, 4] }]);
        let b = paper_side_buffers(
            &pos,
            &normals,
            &app,
            ViewMode::LayerColor,
            Some((&steps, steps.blend(1.0))),
        );
        assert_eq!(b.colors_toward[0], lin(layer_color(2, 4)));
        assert_eq!(b.colors_toward[3], lin(layer_color(4, 4)));
        assert_eq!(b.colors_toward[0], b.colors_away[0]);
        let none = paper_side_buffers(&pos, &normals, &app, ViewMode::LayerColor, None);
        assert_eq!(none.colors_toward[0], lin(UNKNOWN_LAYER_COLOR), "sin dato: gris, no una capa");
    }

    fn escalones_1_4() -> LayerSteps {
        LayerSteps::new(vec![
            crate::layer_steps::LayerStep { u: 0.0, counts: vec![1] },
            crate::layer_steps::LayerStep { u: 1.0, counts: vec![4] },
        ])
    }

    fn color_con_la_barra_en(steps: &LayerSteps, bar: f64) -> [f32; 4] {
        let app = RenderAppearance::default();
        let (mut t, mut a) = (Vec::new(), Vec::new());
        let normals = vec![Vec3::Y.to_array(); 3];
        paper_side_colors_into(
            &mut t,
            &mut a,
            &normals,
            &app,
            ViewMode::LayerColor,
            Some((steps, steps.blend(bar))),
        );
        assert_eq!(t[0], a[0], "igual por los dos lados");
        t[0]
    }

    /// GARANTIZA: con el papel plano «Número de capas por color» enseña el color de 1 capa, no los
    /// de la figura terminada.
    #[test]
    fn capas_por_color_con_el_papel_plano_es_una_capa() {
        let s = escalones_1_4();
        assert_eq!(color_con_la_barra_en(&s, 0.0), lin(layer_color(1, 4)));
        assert_eq!(color_con_la_barra_en(&s, 0.3), lin(layer_color(1, 4)));
    }

    /// GARANTIZA: dentro de la ventana final del tramo el color es una mezcla de los dos de la
    /// leyenda (en sRGB lineal) y al llegar al hito es exactamente el del hito.
    #[test]
    fn capas_por_color_mezcla_los_dos_colores_en_la_ventana() {
        let s = escalones_1_4();
        let (a, b) = (lin(layer_color(1, 4)), lin(layer_color(4, 4)));
        let w = s.blend(0.95).alpha;
        assert!(w > 0.0 && w < 1.0);
        let c = color_con_la_barra_en(&s, 0.95);
        for k in 0..3 {
            let want = a[k] + (b[k] - a[k]) * w;
            assert!((c[k] - want).abs() < 1e-6, "canal {k}");
        }
        assert_ne!(c, a);
        assert_ne!(c, b);
        assert_eq!(color_con_la_barra_en(&s, 1.0), b, "en el hito, el color exacto");
    }

    /// GARANTIZA: fuera de la ventana el color es EXACTAMENTE el de la leyenda del escalón.
    #[test]
    fn capas_por_color_fuera_de_la_ventana_es_el_color_de_la_leyenda() {
        let s = escalones_1_4();
        for bar in [0.1, 0.5, 0.84] {
            assert_eq!(color_con_la_barra_en(&s, bar), lin(layer_color(1, 4)), "barra {bar}");
        }
    }

    /// GARANTIZA: los textos de «Sombreado por capas» y «Número de capas por color» ya no hablan de
    /// aproximación: es exacto en cada estado plano.
    #[test]
    fn la_explicacion_de_la_densidad_no_dice_aproximacion() {
        for mode in [ViewMode::LayerDensity, ViewMode::LayerColor] {
            let text = mode.explanation();
            assert!(!text.contains("aproxim"), "{mode:?}: {text}");
            assert!(text.contains("pliegue"), "{mode:?}: {text}");
        }
    }

    /// GARANTIZA: «Capas por color» está disponible con la pista al mando aunque la barra no esté
    /// al 100 % (cada región conserva el color de su número de capas final), y no sin plegado
    /// completo; no necesita la figura aparte y su etiqueta dice que cuenta capas.
    #[test]
    fn layer_color_is_available_along_the_whole_track() {
        use LayerSupport::*;
        let why = |s| RenderAppearance::unavailable_reason(ViewMode::LayerColor, s);
        assert!(why(Available).is_none() && why(NeedsBarAtEnd).is_none());
        assert!(why(NeedsCompleteFold).unwrap().contains("plegado completo"));
        assert!(!ViewMode::LayerColor.needs_figure());
        assert_eq!(ViewMode::LayerColor.kind(), ModeKind::Physical, "es un conteo geométrico");
        assert_eq!(ViewMode::LayerColor.label(), "Número de capas por color");
        let app = RenderAppearance { mode: ViewMode::LayerColor, ..RenderAppearance::default() };
        assert_eq!(app.effective_mode(NeedsBarAtEnd), ViewMode::LayerColor);
        assert_eq!(app.effective_mode(NeedsCompleteFold), ViewMode::Natural);
        assert!(ViewMode::ALL.contains(&ViewMode::LayerColor));
    }

    /// GARANTIZA: los modos que pintan la pista con datos de capas bajo demanda son «número de
    /// capas por color» y «densidad»; con los datos aún en cálculo se ven en modo básico (el
    /// motivo lo dice), y la transparencia, que no usa esos datos, no los espera.
    #[test]
    fn track_layer_modes_wait_for_their_data_and_show_the_basic_paper_meanwhile() {
        use LayerSupport::*;
        assert!(ViewMode::LayerColor.needs_track_layers());
        assert!(ViewMode::LayerDensity.needs_track_layers());
        for other in [
            ViewMode::Natural,
            ViewMode::FrontBack,
            ViewMode::FaceOrientation,
            ViewMode::LayerAlpha,
        ] {
            assert!(!other.needs_track_layers(), "{other:?}");
        }
        for mode in [ViewMode::LayerColor, ViewMode::LayerDensity] {
            let why = RenderAppearance::unavailable_reason(mode, Calculating);
            assert_eq!(why, Some("Calculando capas…"), "{mode:?}");
            let app = RenderAppearance { mode, ..RenderAppearance::default() };
            assert_eq!(app.effective_mode(Calculating), ViewMode::Natural, "{mode:?}");
        }
    }

    /// GARANTIZA: la opacidad se acota a [25 %, 100 %] (un valor no finito es opaco) y solo por
    /// debajo del 100 % cuenta como translúcida.
    #[test]
    fn opacity_is_clamped_and_only_below_one_is_translucent() {
        assert_eq!(clamp_opacity(0.5), 0.5);
        assert_eq!(clamp_opacity(0.0), MIN_PAPER_OPACITY);
        assert_eq!(clamp_opacity(7.0), 1.0);
        assert_eq!(clamp_opacity(f32::NAN), 1.0);
        assert!(!is_translucent(1.0) && !is_translucent(f32::NAN) && !is_translucent(3.0));
        assert!(is_translucent(0.99) && is_translucent(0.0));
        assert_eq!(RenderAppearance::default().paper_opacity, 1.0, "por defecto, sin cambio");
    }

    /// GARANTIZA: translúcido = mezcla alfa con la opacidad pedida (acotada) y SIN tocar el color
    /// del material; al volver al 100 % el material queda idéntico al original (opaco, alfa 1):
    /// ni material ni coste distintos.
    #[test]
    fn full_opacity_restores_the_original_material_exactly() {
        use bevy::color::Alpha;
        use bevy::prelude::{AlphaMode, StandardMaterial};
        let original = StandardMaterial {
            base_color: Color::srgb(0.93, 0.91, 0.86),
            perceptual_roughness: 0.9,
            cull_mode: None,
            double_sided: true,
            ..Default::default()
        };
        let mut m = original.clone();
        apply_opacity(&mut m, 0.4);
        assert_eq!(m.alpha_mode, AlphaMode::Blend);
        assert!((m.base_color.alpha() - 0.4).abs() < 1e-6);
        assert_eq!(
            m.base_color.to_srgba().red,
            original.base_color.to_srgba().red,
            "el color no cambia"
        );
        apply_opacity(&mut m, 0.0);
        assert!((m.base_color.alpha() - MIN_PAPER_OPACITY).abs() < 1e-6, "se acota");
        apply_opacity(&mut m, 1.0);
        assert_eq!(m.alpha_mode, AlphaMode::Opaque);
        assert_eq!(m.base_color, original.base_color);
        assert_eq!(m.alpha_mode, original.alpha_mode);
        assert_eq!((m.cull_mode, m.double_sided), (original.cull_mode, original.double_sided));
    }

    /// GARANTIZA: recolorear sin copiar la geometría da los mismos colores que `paper_side_buffers`
    /// (un color por vértice, tres por triángulo) y reusa los búferes entre llamadas.
    #[test]
    fn paper_side_colors_into_matches_the_full_buffers_and_reuses_the_vectors() {
        let app = RenderAppearance::default();
        let l = light_direction();
        let pos = vec![[0.0; 3]; 6];
        let mut normals = vec![l.to_array(); 3];
        normals.extend(vec![(-l).to_array(); 3]);
        let full = paper_side_buffers(&pos, &normals, &app, ViewMode::FrontBack, None);
        assert_eq!(full.indices, (0..6).collect::<Vec<u32>>());
        let (mut t, mut a) = (Vec::new(), Vec::new());
        paper_side_colors_into(&mut t, &mut a, &normals, &app, ViewMode::FrontBack, None);
        assert_eq!((&t, &a), (&full.colors_toward, &full.colors_away));
        let (pt, pa) = (t.as_ptr(), a.as_ptr());
        paper_side_colors_into(&mut t, &mut a, &normals, &app, ViewMode::FaceOrientation, None);
        assert_eq!((t.as_ptr(), a.as_ptr()), (pt, pa), "sin reservar de nuevo");
        assert_eq!(t.len(), 6);
    }

    /// GARANTIZA: dos triángulos de la misma cara (misma normal en los nodos que comparten) salen
    /// con el mismo color a los dos lados de su arista: no se ve un pliegue fantasma.
    #[test]
    fn an_edge_inside_a_face_does_not_show_as_a_fold() {
        let l = light_direction();
        let (a, b) = (l.to_array(), l.any_orthonormal_vector().to_array());
        let shared = (l + l.any_orthonormal_vector() * 0.3).normalize().to_array();
        // la arista común son las esquinas 1 y 2 del primero, y 1 y 0 del segundo
        let normals = [a, shared, shared, shared, shared, b];
        for mode in [ViewMode::FrontBack, ViewMode::FaceOrientation, ViewMode::LayerDensity] {
            let app = RenderAppearance::default();
            let (mut t, mut w) = (Vec::new(), Vec::new());
            paper_side_colors_into(&mut t, &mut w, &normals, &app, mode, None);
            assert_eq!((t[1], t[2], w[1]), (t[4], t[3], w[4]), "{mode:?}");
            assert_ne!(t[0], t[5], "{mode:?}: la luz sí cambia a lo largo de la cara");
        }
    }

    /// GARANTIZA: cada modo declara si es físico o ilustrativo y todos tienen texto.
    #[test]
    fn every_mode_is_labelled() {
        for m in ViewMode::ALL {
            assert!(!m.label().is_empty() && !m.explanation().is_empty());
        }
        assert_eq!(ViewMode::FrontBack.kind(), ModeKind::Physical);
        assert_eq!(ViewMode::FaceOrientation.kind(), ModeKind::Illustrative);
        assert_eq!(ViewMode::LayerAlpha.kind(), ModeKind::Illustrative);
    }

    /// GARANTIZA: los trozos del trazo discontinuo cubren la línea, caben en ella y alternan.
    #[test]
    fn dashes_stay_on_the_line_and_alternate() {
        let a = Vec3::ZERO;
        let b = Vec3::new(1.0, 0.0, 0.0);
        let segs = dash_segments(a, b, 0.1, 0.05);
        assert!(segs.len() > 3);
        assert_eq!(segs[0].0, a);
        assert!((segs.last().unwrap().1 - b).length() < 1e-6, "termina en b");
        for w in segs.windows(2) {
            assert!(w[1].0.x > w[0].1.x, "hay hueco entre trazos");
        }
        for (p, q) in &segs {
            assert!(p.x >= 0.0 && q.x <= 1.0 + 1e-6 && p.y == 0.0 && q.y == 0.0);
        }
        // Línea más corta que un trazo, o parámetros degenerados: una sola línea, sin bucle infinito.
        assert_eq!(dash_segments(a, Vec3::new(0.05, 0.0, 0.0), 0.1, 0.05).len(), 1);
        assert_eq!(dash_segments(a, b, 0.0, 0.05), vec![(a, b)]);
        assert_eq!(dash_segments(a, Vec3::splat(f32::NAN), 0.1, 0.05).len(), 1);
    }
}
