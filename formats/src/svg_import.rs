//! Import SVG → `CreasePattern` (alcance MINIMO UTIL, decidido con el
//! usuario): rectas, color de trazo y transformaciones. Cierra el circulo del
//! export de [`crate::svg`] y abre la puerta a los patrones dibujados en
//! Inkscape o Illustrator.
//!
//! ## Limites DECLARADOS
//!
//! - **Solo rectas.** Una curva Bezier no es un pliegue para el motor de este
//!   proyecto, y aplanarla en silencio inventaria geometria. Se reporta, y el
//!   `path` que la contiene se descarta ENTERO: media geometria es peor que
//!   ninguna, porque parece correcta.
//! - **El eje `y` se INVIERTE**, y DESPUES de transformar. En SVG crece hacia
//!   abajo y en el documento hacia arriba ([`crate::svg`] emite un volteo al
//!   exportar); sin deshacerlo el patron entraria REFLEJADO, que es un error
//!   dificil de ver y facil de creerse.
//! - **`transform`: `translate`, `scale`, `matrix` y `rotate`**, compuestos
//!   desde la raiz. `skewX`/`skewY` se reportan: son afines validas, pero nadie
//!   dibuja un patron con cizalla a proposito y preferimos decirlo a aplicarlo
//!   sin que se vea.
//! - **El verde (corte) y el magenta (libre) de Origami Simulator NO se
//!   soportan**, se reportan. `CreaseAssignment::Cut` exige que sus dos
//!   extremos sean de frontera (`bar_hinge` rechaza lo contrario), y un corte
//!   suelto de un SVG cualquiera produciria un patron invalido. Antes decirlo
//!   que colar geometria que revienta aguas abajo.
//! - **Una imagen incrustada no es un patron.** Ahi no hay geometria que leer,
//!   solo pixeles: convertir la foto de un patron en pliegues es deteccion de
//!   lineas, otro problema.

use std::collections::HashMap;

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Vertex};

/// Distancia MAXIMA (euclidea en RGB normalizado a `[0,1]`) a la que un trazo
/// se acepta como uno de los colores de la leyenda.
///
/// Existe porque los dos convenios de la comunidad NO coinciden: Origami
/// Simulator exige rojo puro `#ff0000` y azul `#0000ff`, mientras la leyenda de
/// ORIPA —la que emite [`crate::svg`]— usa `#d94033` y `#3373e6`. Con
/// comparacion exacta este importador rechazaria sus propios ficheros.
pub const COLOR_TOLERANCE: f64 = 0.35;

/// Una recta: sus dos extremos. Alias para que las firmas no disparen
/// `clippy::type_complexity` con la tupla de tuplas desnuda.
type Straight = ((f64, f64), (f64, f64));

/// Un segmento ya interpretado: sus dos extremos y lo que significa su trazo.
type ColoredSeg = ((f64, f64), (f64, f64), CreaseAssignment);

/// Aviso no bloqueante del import: lo que el SVG traia y no se pudo usar.
/// Nunca se calla — mismo criterio que el resto de los importadores.
#[derive(Debug, Clone, PartialEq)]
pub enum SvgNote {
    /// Trazo que no se parece a ningun color de la leyenda: el segmento se
    /// ignora en vez de inventarle un pliegue.
    UnknownStroke { color: String },
    /// Color reconocido de la leyenda pero fuera de alcance (verde = corte,
    /// magenta = libre). Ver los limites del modulo.
    UnsupportedStroke { color: String },
    /// El fichero usa el convenio del GUION (hay trazos discontinuos) pero no
    /// salio ninguna montana: los trazos negros continuos se leyeron como
    /// borde, y alguno podria ser una montana. El negro continuo es ambiguo
    /// —borde y montana se dibujan igual— y eso se dice, no se adivina.
    DashConvention,
    /// Un `path` con comandos de CURVA (`C S Q T A`). Se descarta entero.
    CurvedPath { command: char },
    /// Una funcion de `transform` fuera de alcance (`skewX`, `skewY`).
    UnsupportedTransform { name: String },
    /// Ni una montana ni un valle: todo el patron entro como borde. Es lo que
    /// pasa al releer un export del perfil de IMPRESION, que pinta los dos
    /// tipos de pliegue en negro y los distingue por el guion, no por el color.
    /// El importador no puede adivinar cual era cual, pero si puede decirlo.
    AllBlack,
}

/// Aviso de CONTENIDO del SVG (campo aparte de [`SvgNote`] a proposito: el
/// cliente empareja `SvgNote` exhaustivamente y una variante nueva romperia
/// su compilacion). Nunca se calla.
#[derive(Debug, Clone, PartialEq)]
pub enum SvgContentNote {
    /// El SVG trae `count` elemento(s) `<image>`: se ignoran (son pixeles, no
    /// geometria).
    EmbeddedImage { count: usize },
    /// `count` pliegue(s) de montana/valle con opacidad < 1. Origami Simulator
    /// usa la opacidad como angulo de plegado parcial; aqui el pliegue se lee
    /// completo.
    OpacityIgnored { count: usize },
}

impl SvgContentNote {
    /// El aviso en texto para el usuario (barra de estado y avisos de la lista).
    pub fn text(&self) -> String {
        match self {
            SvgContentNote::EmbeddedImage { count } => format!(
                "{count} imagen(es) incrustada(s) ignorada(s): son píxeles, no trazos que plegar"
            ),
            SvgContentNote::OpacityIgnored { count } => format!(
                "{count} pliegue(s) con opacidad menor que 1: la opacidad se ignora y el \
                 pliegue entra completo"
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SvgError {
    Xml(String),
    /// Ni una recta con color de la leyenda: no hay patron que importar.
    NoSegments,
    /// Ni una recta, pero SI paths con curvas: es una imagen vectorizada
    /// (potrace, «calcar mapa de bits»), cuyos pliegues son huecos entre
    /// rellenos y no lineas.
    TracedImage,
    /// No hay ninguna recta, pero SI `count` imagen(es) incrustada(s): el
    /// SVG es una foto envuelta en XML, no un patron vectorial.
    EmbeddedImageOnly {
        count: usize,
    },
}

impl std::fmt::Display for SvgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SvgError::Xml(e) => write!(f, "SVG ilegible: {e}"),
            SvgError::NoSegments => write!(
                f,
                "el SVG no tiene ninguna recta con color de la leyenda (montaña roja, valle azul, contorno negro)"
            ),
            SvgError::TracedImage => write!(
                f,
                "el SVG es una imagen vectorizada (rellenos con curvas, como los de potrace): no trae los pliegues como líneas; importa la imagen original (PNG) o un FOLD/.cp"
            ),
            SvgError::EmbeddedImageOnly { count } => write!(
                f,
                "el SVG solo contiene {count} imagen(es) incrustada(s) y ninguna recta: son píxeles, \
                 no un patrón vectorial"
            ),
        }
    }
}

/// Resultado de [`parse`]: el patron crudo (sin caras — el editor las re-deriva
/// con `planarize`) y los avisos que la UI debe mostrar.
#[derive(Debug)]
pub struct SvgOutcome {
    pub cp: CreasePattern,
    pub notes: Vec<SvgNote>,
    /// Avisos de contenido (imagen incrustada, opacidad ignorada).
    pub content_notes: Vec<SvgContentNote>,
}

/// Matriz afin de SVG `[[a c e], [b d f], [0 0 1]]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Affine {
    pub(crate) a: f64,
    pub(crate) b: f64,
    pub(crate) c: f64,
    pub(crate) d: f64,
    pub(crate) e: f64,
    pub(crate) f: f64,
}

impl Affine {
    pub(crate) const IDENTITY: Affine = Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    /// `self` aplicada DESPUES de `inner`: el grupo de fuera transforma lo que
    /// el de dentro ya coloco. Es el orden de SVG, y equivocarlo desplaza el
    /// patron de forma plausible pero incorrecta.
    pub(crate) fn compose(self, inner: Affine) -> Affine {
        Affine {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            e: self.a * inner.e + self.c * inner.f + self.e,
            f: self.b * inner.e + self.d * inner.f + self.f,
        }
    }

    pub(crate) fn apply(self, p: (f64, f64)) -> (f64, f64) {
        (self.a * p.0 + self.c * p.1 + self.e, self.b * p.0 + self.d * p.1 + self.f)
    }
}

/// Lo que significa un color de trazo.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Meaning {
    Assignment(CreaseAssignment),
    /// De la leyenda, pero fuera de alcance (ver los limites del modulo).
    Unsupported,
}

/// La leyenda, con los DOS convenios. Gana el mas cercano, si entra en
/// [`COLOR_TOLERANCE`].
const LEGEND: &[((u8, u8, u8), Meaning)] = &[
    ((0xff, 0x00, 0x00), Meaning::Assignment(CreaseAssignment::Mountain)), // Origami Simulator
    ((0xd9, 0x40, 0x33), Meaning::Assignment(CreaseAssignment::Mountain)), // leyenda ORIPA
    ((0x00, 0x00, 0xff), Meaning::Assignment(CreaseAssignment::Valley)),
    ((0x33, 0x73, 0xe6), Meaning::Assignment(CreaseAssignment::Valley)),
    ((0x00, 0x00, 0x00), Meaning::Assignment(CreaseAssignment::Border)),
    ((0xff, 0xff, 0x00), Meaning::Assignment(CreaseAssignment::Flat)), // faceta: no pliega
    // Gris de construccion de la leyenda de ORIPA, el que emite `crate::svg` para las auxiliares
    // y los tramos «sin plegar»: vuelven como `Flat` (referencia) y no se pierden en silencio.
    ((0x73, 0x8c, 0x9e), Meaning::Assignment(CreaseAssignment::Flat)),
    ((0x00, 0xff, 0x00), Meaning::Unsupported), // corte
    ((0xff, 0x00, 0xff), Meaning::Unsupported), // libre
];

/// Acepta `#rgb`, `#rrggbb`, `rgb(r,g,b)` y los nombres de la leyenda.
fn parse_color(raw: &str) -> Option<(u8, u8, u8)> {
    let s = raw.trim().to_ascii_lowercase();
    if let Some(hex) = s.strip_prefix('#') {
        let d = |i: usize, n: usize| u8::from_str_radix(hex.get(i..i + n)?, 16).ok();
        return match hex.len() {
            3 => Some((d(0, 1)? * 17, d(1, 1)? * 17, d(2, 1)? * 17)),
            6 => Some((d(0, 2)?, d(2, 2)?, d(4, 2)?)),
            _ => None,
        };
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|x| x.strip_suffix(')')) {
        let v: Vec<u8> = inner.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        return (v.len() == 3).then(|| (v[0], v[1], v[2]));
    }
    match s.as_str() {
        "red" => Some((0xff, 0, 0)),
        "blue" => Some((0, 0, 0xff)),
        "black" => Some((0, 0, 0)),
        "yellow" => Some((0xff, 0xff, 0)),
        "lime" | "green" => Some((0, 0xff, 0)),
        "magenta" | "fuchsia" => Some((0xff, 0, 0xff)),
        _ => None,
    }
}

/// El significado del trazo por PROXIMIDAD (ver [`COLOR_TOLERANCE`]).
fn meaning_of(raw: &str) -> Option<Meaning> {
    let (r, g, b) = parse_color(raw)?;
    let dist2 = |(cr, cg, cb): (u8, u8, u8)| {
        let d = |a: u8, b: u8| (f64::from(a) - f64::from(b)) / 255.0;
        d(r, cr).powi(2) + d(g, cg).powi(2) + d(b, cb).powi(2)
    };
    LEGEND
        .iter()
        .map(|&(c, m)| (dist2(c), m))
        .filter(|(d, _)| *d <= COLOR_TOLERANCE * COLOR_TOLERANCE)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, m)| m)
}

/// El color de trazo EFECTIVO: el atributo `stroke`, o `stroke:` dentro de
/// `style` (lo que emite Inkscape), tomado del ancestro mas cercano que lo
/// declare — en SVG el trazo se HEREDA por grupos.
fn stroke_of(node: roxmltree::Node) -> Option<String> {
    for n in node.ancestors() {
        if let Some(s) = n.attribute("stroke") {
            return Some(s.to_string());
        }
        if let Some(style) = n.attribute("style") {
            for decl in style.split(';') {
                if let Some((k, v)) = decl.split_once(':') {
                    if k.trim().eq_ignore_ascii_case("stroke") {
                        return Some(v.trim().to_string());
                    }
                }
            }
        }
    }
    None
}

/// Si el trazo es DISCONTINUO: `stroke-dasharray` en el atributo o dentro de
/// `style`, heredado del ancestro mas cercano que lo declare, igual que el
/// color. `none` y una lista de ceros cuentan como continuo.
fn dashed(node: roxmltree::Node) -> bool {
    for n in node.ancestors() {
        let valor = n.attribute("stroke-dasharray").map(str::to_string).or_else(|| {
            n.attribute("style").and_then(|style| {
                style.split(';').find_map(|decl| {
                    let (k, v) = decl.split_once(':')?;
                    k.trim().eq_ignore_ascii_case("stroke-dasharray").then(|| v.trim().to_string())
                })
            })
        });
        if let Some(v) = valor {
            let v = v.trim().to_ascii_lowercase();
            if v == "none" || v.is_empty() {
                return false;
            }
            return v.split(|c: char| c == ',' || c.is_whitespace()).any(|t| {
                t.trim_end_matches(|c: char| c.is_ascii_alphabetic())
                    .parse::<f64>()
                    .is_ok_and(|n| n > 0.0)
            });
        }
    }
    false
}

/// Una opacidad SVG (`0.5` o `50%`) como fraccion; `None` si no se entiende.
fn parse_opacity(raw: &str) -> Option<f64> {
    let t = raw.trim();
    match t.strip_suffix('%') {
        Some(p) => p.trim().parse::<f64>().ok().map(|v| v / 100.0),
        None => t.parse::<f64>().ok(),
    }
    .filter(|v| v.is_finite())
}

/// La opacidad MINIMA que declara el propio elemento: atributos `opacity` y
/// `stroke-opacity`, y esas mismas propiedades dentro de `style`. La de un
/// grupo ANCESTRO no se mira (limite declarado: Origami Simulator pone la
/// opacidad en cada pliegue).
fn opacity_of(node: roxmltree::Node) -> Option<f64> {
    let mut found: Vec<f64> = Vec::new();
    for name in ["opacity", "stroke-opacity"] {
        found.extend(node.attribute(name).and_then(parse_opacity));
    }
    if let Some(style) = node.attribute("style") {
        for decl in style.split(';') {
            if let Some((k, v)) = decl.split_once(':') {
                let k = k.trim();
                if k.eq_ignore_ascii_case("opacity") || k.eq_ignore_ascii_case("stroke-opacity") {
                    found.extend(parse_opacity(v));
                }
            }
        }
    }
    found.into_iter().min_by(f64::total_cmp)
}

fn num(node: roxmltree::Node, name: &str) -> Option<f64> {
    node.attribute(name)?.trim().parse().ok()
}

/// Los numeros de un `points`, un `d` o los argumentos de un `transform`, en
/// orden. Separadores: espacios, comas y saltos de linea, que SVG admite
/// mezclados.
fn numbers(raw: &str) -> Vec<f64> {
    raw.split(|c: char| c.is_whitespace() || c == ',').filter_map(|t| t.parse().ok()).collect()
}

/// Un aviso por MOTIVO, no uno por segmento: cincuenta rectas grises son un
/// aviso, no cincuenta lineas en la barra de estado.
fn push_unique(notes: &mut Vec<SvgNote>, n: SvgNote) {
    if !notes.contains(&n) {
        notes.push(n);
    }
}

/// Un `transform` como matriz. Las funciones se aplican de IZQUIERDA a DERECHA:
/// la primera envuelve a las siguientes.
fn parse_transform(raw: &str, notes: &mut Vec<SvgNote>) -> Affine {
    let mut acc = Affine::IDENTITY;
    let mut rest = raw;
    while let Some(open) = rest.find('(') {
        let name: String =
            rest[..open].chars().filter(|c| c.is_ascii_alphabetic()).collect::<String>();
        let Some(close) = rest[open..].find(')') else { break };
        let args = numbers(&rest[open + 1..open + close]);
        rest = &rest[open + close + 1..];
        let m = match name.to_ascii_lowercase().as_str() {
            "translate" => Affine {
                e: *args.first().unwrap_or(&0.0),
                f: *args.get(1).unwrap_or(&0.0),
                ..Affine::IDENTITY
            },
            "scale" => {
                let sx = *args.first().unwrap_or(&1.0);
                // `scale(s)` con un solo argumento escala los DOS ejes.
                Affine { a: sx, d: *args.get(1).unwrap_or(&sx), ..Affine::IDENTITY }
            }
            "matrix" if args.len() == 6 => {
                Affine { a: args[0], b: args[1], c: args[2], d: args[3], e: args[4], f: args[5] }
            }
            "rotate" => {
                let (sin, cos) = args.first().unwrap_or(&0.0).to_radians().sin_cos();
                let r = Affine { a: cos, b: sin, c: -sin, d: cos, ..Affine::IDENTITY };
                // `rotate(deg cx cy)` gira alrededor de un centro: trasladar,
                // girar y volver.
                match (args.get(1), args.get(2)) {
                    (Some(&cx), Some(&cy)) => Affine { e: cx, f: cy, ..Affine::IDENTITY }
                        .compose(r)
                        .compose(Affine { e: -cx, f: -cy, ..Affine::IDENTITY }),
                    _ => r,
                }
            }
            "" => continue,
            other => {
                push_unique(notes, SvgNote::UnsupportedTransform { name: other.to_string() });
                continue;
            }
        };
        acc = acc.compose(m);
    }
    acc
}

/// La transformacion EFECTIVA de un nodo: el producto desde la raiz hacia
/// dentro. Sin esto un SVG con grupos entra DESPLAZADO — el fallo clasico de
/// los importadores ingenuos, porque el patron parece plegable y no lo es.
fn effective_transform(node: roxmltree::Node, notes: &mut Vec<SvgNote>) -> Affine {
    let mut chain: Vec<roxmltree::Node> = node.ancestors().collect();
    chain.reverse(); // de la raiz al nodo
    let mut acc = Affine::IDENTITY;
    for n in chain {
        if let Some(raw) = n.attribute("transform") {
            acc = acc.compose(parse_transform(raw, notes));
        }
    }
    acc
}

/// Encadena puntos en rectas consecutivas. `close` une el ultimo con el primero
/// (poligono, `rect`).
fn chain_points(points: &[(f64, f64)], close: bool) -> Vec<Straight> {
    let mut out: Vec<Straight> = points.windows(2).map(|w| (w[0], w[1])).collect();
    if close && points.len() > 2 {
        out.push((points[points.len() - 1], points[0]));
    }
    out
}

/// Parte un `d` de `path` en grupos `(comando, argumentos)`.
fn path_groups(d: &str) -> Vec<(char, Vec<f64>)> {
    let mut groups: Vec<(char, Vec<f64>)> = Vec::new();
    let mut current: Option<(char, String)> = None;
    for ch in d.chars() {
        if ch.is_ascii_alphabetic() {
            if let Some((cmd, args)) = current.take() {
                groups.push((cmd, numbers(&args)));
            }
            current = Some((ch, String::new()));
        } else if let Some((_, args)) = current.as_mut() {
            args.push(ch);
        }
    }
    if let Some((cmd, args)) = current {
        groups.push((cmd, numbers(&args)));
    }
    groups
}

/// Las rectas de un `d`, o el comando de CURVA que descarta el path entero.
///
/// Soporta `M L H V Z`, absolutos y relativos. Un par de coordenadas suelto
/// tras una `M` es un `L` implicito: lo dice la spec de SVG y lo emiten los
/// editores.
fn path_segments(d: &str) -> Result<Vec<Straight>, char> {
    let mut segs: Vec<Straight> = Vec::new();
    let mut cur = (0.0_f64, 0.0_f64);
    let mut start = cur;
    for (cmd, args) in path_groups(d) {
        let rel = cmd.is_lowercase();
        match cmd.to_ascii_uppercase() {
            'C' | 'S' | 'Q' | 'T' | 'A' => return Err(cmd),
            'M' => {
                for (i, pair) in args.chunks_exact(2).enumerate() {
                    let p =
                        if rel { (cur.0 + pair[0], cur.1 + pair[1]) } else { (pair[0], pair[1]) };
                    if i == 0 {
                        start = p;
                    } else {
                        segs.push((cur, p)); // par suelto tras M = L implicito
                    }
                    cur = p;
                }
            }
            'L' => {
                for pair in args.chunks_exact(2) {
                    let p =
                        if rel { (cur.0 + pair[0], cur.1 + pair[1]) } else { (pair[0], pair[1]) };
                    segs.push((cur, p));
                    cur = p;
                }
            }
            'H' => {
                for &a in &args {
                    let p = if rel { (cur.0 + a, cur.1) } else { (a, cur.1) };
                    segs.push((cur, p));
                    cur = p;
                }
            }
            'V' => {
                for &a in &args {
                    let p = if rel { (cur.0, cur.1 + a) } else { (cur.0, a) };
                    segs.push((cur, p));
                    cur = p;
                }
            }
            'Z' => {
                if cur != start {
                    segs.push((cur, start));
                }
                cur = start;
            }
            _ => {}
        }
    }
    Ok(segs)
}

/// La geometria RECTA de un elemento, si es una forma que sepamos leer.
fn geometry_of(node: roxmltree::Node, notes: &mut Vec<SvgNote>) -> Option<Vec<Straight>> {
    match node.tag_name().name() {
        "line" => {
            let (x1, y1) = (num(node, "x1")?, num(node, "y1")?);
            let (x2, y2) = (num(node, "x2")?, num(node, "y2")?);
            Some(vec![((x1, y1), (x2, y2))])
        }
        "polyline" | "polygon" => {
            let pts: Vec<(f64, f64)> = numbers(node.attribute("points").unwrap_or_default())
                .chunks_exact(2)
                .map(|c| (c[0], c[1]))
                .collect();
            Some(chain_points(&pts, node.tag_name().name() == "polygon"))
        }
        // `rect` es como Inkscape dibuja el contorno del papel.
        "rect" => {
            let (x, y) = (num(node, "x")?, num(node, "y")?);
            let (w, h) = (num(node, "width")?, num(node, "height")?);
            Some(chain_points(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], true))
        }
        "path" => match path_segments(node.attribute("d").unwrap_or_default()) {
            Ok(segs) => Some(segs),
            Err(command) => {
                push_unique(notes, SvgNote::CurvedPath { command });
                None
            }
        },
        _ => None,
    }
}

/// Importa un SVG como `CreasePattern`. Ver los limites del modulo.
pub fn parse(text: &str) -> Result<SvgOutcome, SvgError> {
    // `allow_dtd`: el DOCTYPE estandar de SVG 1.0/1.1 lo escriben Illustrator,
    // potrace y muchas herramientas, y sin esto se rechazaba el fichero entero.
    // Es seguro: `roxmltree` no descarga DTD externos y conserva su defensa
    // contra la expansion de entidades («billion laughs»).
    let opciones = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(text, opciones)
        .map_err(|e| SvgError::Xml(e.to_string()))?;
    let mut notes: Vec<SvgNote> = Vec::new();
    let mut segments: Vec<ColoredSeg> = Vec::new();
    // Contadores de los avisos de CONTENIDO (ver `SvgContentNote`).
    let mut images = 0usize;
    let mut partial_opacity = 0usize;
    // El perfil de IMPRESION de este proyecto (`crate::svg::PRINT_MARK`): montana y contorno van
    // en negro continuo y solo los distingue el GROSOR (el contorno, el `polygon`, mas grueso).
    // Con la marca, una recta negra continua MAS FINA que el contorno es una montana (11.6b); sin
    // ella (un SVG ajeno) el negro continuo sigue siendo ambiguo y se avisa, como siempre.
    let marcado = doc.root_element().attribute("data-origami-patterns") == Some("impresion");
    let ancho_contorno = marcado
        .then(|| doc.descendants().find(|n| n.has_tag_name("polygon")))
        .flatten()
        .and_then(|n| num(n, "stroke-width"));

    for node in doc.descendants().filter(|n| n.is_element()) {
        if node.tag_name().name() == "image" {
            images += 1;
            continue;
        }
        // La GEOMETRIA primero: si el elemento no es una forma recta que
        // sepamos leer, su color no se mira — asi un `<text>` gris no genera un
        // aviso de trazo desconocido.
        let Some(geom) = geometry_of(node, &mut notes) else { continue };
        if geom.is_empty() {
            continue;
        }
        let Some(raw) = stroke_of(node) else { continue };
        // El GUION manda sobre el color: un contorno de papel jamas se dibuja
        // discontinuo, asi que un trazo negro a rayas es un valle, no un borde.
        // Es la convencion de los patrones de libro y la del perfil de
        // Impresion de este proyecto. La excepcion es el color de lo que NO pliega (el gris de
        // construccion que emite `crate::svg` con guion, o el amarillo de faceta): esos
        // trazos son `Flat` aunque vayan a rayas, o una referencia volveria como valle.
        let por_color = meaning_of(&raw);
        let no_pliega = matches!(por_color, Some(Meaning::Assignment(CreaseAssignment::Flat)));
        let mas_fina_que_el_contorno =
            ancho_contorno.is_some_and(|c| num(node, "stroke-width").is_some_and(|w| w < c));
        let significado = if dashed(node) && !no_pliega {
            Some(Meaning::Assignment(CreaseAssignment::Valley))
        } else if por_color == Some(Meaning::Assignment(CreaseAssignment::Border))
            && mas_fina_que_el_contorno
        {
            Some(Meaning::Assignment(CreaseAssignment::Mountain))
        } else {
            por_color
        };
        match significado {
            Some(Meaning::Assignment(a)) => {
                // La opacidad parcial solo importa en lo que PLIEGA: en un
                // borde o una faceta no es un angulo de plegado.
                if matches!(a, CreaseAssignment::Mountain | CreaseAssignment::Valley)
                    && opacity_of(node).is_some_and(|o| o < 1.0 - 1e-9)
                {
                    partial_opacity += 1;
                }
                let t = effective_transform(node, &mut notes);
                for (p, q) in geom {
                    // Transformar PRIMERO y voltear el eje `y` DESPUES: la
                    // matriz esta en coordenadas de SVG (ver el modulo).
                    let (p, q) = (t.apply(p), t.apply(q));
                    segments.push(((p.0, -p.1), (q.0, -q.1), a));
                }
            }
            Some(Meaning::Unsupported) => {
                push_unique(&mut notes, SvgNote::UnsupportedStroke { color: raw })
            }
            None => push_unique(&mut notes, SvgNote::UnknownStroke { color: raw }),
        }
    }

    if segments.is_empty() {
        // Sin rectas: si hay imagen, es una foto envuelta en XML y se dice; si
        // hay curvas, es una imagen vectorizada (potrace).
        if images > 0 {
            return Err(SvgError::EmbeddedImageOnly { count: images });
        }
        let curvas = notes.iter().any(|n| matches!(n, SvgNote::CurvedPath { .. }));
        return Err(if curvas { SvgError::TracedImage } else { SvgError::NoSegments });
    }
    let mut content_notes = Vec::new();
    if images > 0 {
        content_notes.push(SvgContentNote::EmbeddedImage { count: images });
    }
    if partial_opacity > 0 {
        content_notes.push(SvgContentNote::OpacityIgnored { count: partial_opacity });
    }

    if segments.iter().all(|(_, _, a)| matches!(a, CreaseAssignment::Border)) {
        push_unique(&mut notes, SvgNote::AllBlack);
    } else if !segments.iter().any(|(_, _, a)| matches!(a, CreaseAssignment::Mountain))
        && segments.iter().any(|(_, _, a)| matches!(a, CreaseAssignment::Valley))
    {
        push_unique(&mut notes, SvgNote::DashConvention);
    }

    // Vertices unicos por posicion cuantizada: dos rectas que se tocan deben
    // COMPARTIR el vertice, o el patron llega desconectado al editor.
    let mut index: HashMap<(i64, i64), usize> = HashMap::new();
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut creases: Vec<Crease> = Vec::new();
    let quantize = |v: f64| (v / 1e-9).round() as i64;
    for (a, b, assignment) in segments {
        let mut id_of = |p: (f64, f64)| {
            *index.entry((quantize(p.0), quantize(p.1))).or_insert_with(|| {
                vertices
                    .push(Vertex { position: nalgebra::Point2::new(p.0, p.1), is_boundary: false });
                vertices.len() - 1
            })
        };
        let (v0, v1) = (id_of(a), id_of(b));
        creases.push(Crease { v0, v1, assignment, target_fold_angle: 0.0 });
    }
    for c in &creases {
        if matches!(c.assignment, CreaseAssignment::Border | CreaseAssignment::Cut) {
            vertices[c.v0].is_boundary = true;
            vertices[c.v1].is_boundary = true;
        }
    }

    Ok(SvgOutcome {
        cp: CreasePattern { vertices, creases, faces: Vec::new() },
        notes,
        content_notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA EL CIRCULO: lo que exporta [`crate::svg`] vuelve a entrar con
    /// las mismas asignaciones. No es una prueba de cortesia — el export emite
    /// un `transform` de volteo, asi que este es el caso real que obliga a
    /// aplicar transformaciones, y el color que escribe es el de la leyenda de
    /// ORIPA, no el puro de Origami Simulator.
    #[test]
    fn lo_que_exporta_este_proyecto_vuelve_a_entrar() {
        use editor_core::document::EditorDocument;
        use engine::planar::SegmentAssignment;

        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.add_crease((0.5, 0.0), (0.5, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();

        let out = parse(&crate::svg::to_svg(&d)).expect("el SVG que exportamos re-entra");
        let cuenta =
            |a: CreaseAssignment| out.cp.creases.iter().filter(|c| c.assignment == a).count();
        assert_eq!(cuenta(CreaseAssignment::Mountain), 1, "la montana vuelve como montana");
        assert_eq!(cuenta(CreaseAssignment::Valley), 1, "el valle vuelve como valle");
        assert!(cuenta(CreaseAssignment::Border) >= 4, "y el contorno del papel tambien");
    }

    /// GARANTIZA que un patron TODO NEGRO se avisa. Es lo que exporta el perfil
    /// de Impresion —montana solida y valle discontinuo, ambos negros— y al
    /// releerlo los pliegues son indistinguibles: entrarian todos como borde.
    /// El importador no puede adivinarlo, pero si puede DECIRLO.
    /// GARANTIZA: un SVG con el DOCTYPE estandar de SVG 1.0/1.1 entra. Lo
    /// escriben Illustrator, potrace y muchas otras herramientas, y `roxmltree`
    /// rechaza por defecto cualquier DTD («XML with DTD detected»): el fichero
    /// se perdia entero antes de mirar un solo trazo.
    #[test]
    fn un_svg_con_doctype_estandar_entra() {
        let svg = r##"<?xml version="1.0" standalone="no"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 20010904//EN"
 "http://www.w3.org/TR/2001/REC-SVG-20010904/DTD/svg10.dtd">
<svg xmlns="http://www.w3.org/2000/svg">
    <line x1="0" y1="0" x2="1" y2="0" stroke="#ff0000"/>
</svg>"##;
        let out = parse(svg).expect("el DOCTYPE estandar de SVG no es motivo de rechazo");
        assert_eq!(out.cp.creases.len(), 1);
        assert_eq!(out.cp.creases[0].assignment, CreaseAssignment::Mountain);
    }

    /// GARANTIZA: un SVG que es una imagen VECTORIZADA (potrace, «calcar mapa de
    /// bits») se rechaza diciendo QUE ES. Sus pliegues no son lineas sino los
    /// huecos entre rellenos con curvas; «no hay rectas con color de la leyenda»
    /// era verdad, pero no le decia al usuario que importase el PNG original.
    #[test]
    fn un_svg_vectorizado_de_una_imagen_se_reconoce() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
<g fill="#000000" stroke="none">
<path d="M80 4520 l0 -4430 4435 0 c-70 70 -126 131 -123 136 z"/>
</g>
</svg>"##;
        let err = parse(svg).expect_err("no trae ni una recta");
        assert_eq!(err, SvgError::TracedImage);
        assert!(err.to_string().contains("PNG"), "dice que importar en su lugar: {err}");
    }

    #[test]
    fn un_patron_todo_negro_se_avisa() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <polygon points="0,0 2,0 2,2 0,2" stroke="#000000"/>
            <line x1="1" y1="0" x2="1" y2="2" stroke="#000000"/>
        </svg>"##;
        let out = parse(svg).expect("entra");
        assert!(
            out.notes.iter().any(|n| matches!(n, SvgNote::AllBlack)),
            "todo negro: los pliegues no se distinguen y hay que decirlo: {:?}",
            out.notes
        );
    }

    /// GARANTIZA que las transformaciones ANIDADAS se aplican, y en el orden
    /// correcto: el grupo de fuera desplaza lo que el de dentro ya escalo. Sin
    /// esto un SVG con grupos entra DESPLAZADO, y es el fallo clasico de los
    /// importadores ingenuos: el patron parece plegable y no lo es.
    #[test]
    fn las_transformaciones_anidadas_se_aplican() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <g transform="translate(10 0)">
                <g transform="scale(2)">
                    <line x1="0" y1="0" x2="1" y2="0" stroke="#ff0000"/>
                </g>
            </g>
        </svg>"##;
        let out = parse(svg).expect("importa");
        let c = &out.cp.creases[0];
        let mut xs = [out.cp.vertices[c.v0].position.x, out.cp.vertices[c.v1].position.x];
        xs.sort_by(f64::total_cmp);
        assert_eq!(xs, [10.0, 12.0], "scale(2) y luego translate(10): de x=10 a x=12");

        let con_matriz = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <g transform="matrix(1 0 0 1 5 5)">
                <line x1="0" y1="0" x2="1" y2="0" stroke="#ff0000"/>
            </g>
        </svg>"##;
        let out = parse(con_matriz).expect("importa");
        let c = &out.cp.creases[0];
        let mut xs = [out.cp.vertices[c.v0].position.x, out.cp.vertices[c.v1].position.x];
        xs.sort_by(f64::total_cmp);
        assert_eq!(xs, [5.0, 6.0], "matrix con desplazamiento e=5");
        assert_eq!(
            out.cp.vertices[c.v0].position.y, -5.0,
            "la y se invierte DESPUES de transformar, no antes"
        );
    }

    /// GARANTIZA que una polilinea y un poligono se leen como sus rectas, y que
    /// el poligono CIERRA (su ultimo lado vuelve al primer punto): es como se
    /// dibuja el contorno del papel en cualquier editor vectorial.
    #[test]
    fn polilinea_y_poligono_se_leen_como_rectas() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <polyline points="0,0 1,0 1,1" stroke="#0000ff"/>
            <polygon points="0,0 2,0 2,2 0,2" stroke="black"/>
        </svg>"##;
        let out = parse(svg).expect("importa");
        let valles = out.cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Valley);
        let bordes = out.cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Border);
        assert_eq!(valles.count(), 2, "la polilinea de 3 puntos son 2 rectas, no 3");
        assert_eq!(bordes.count(), 4, "el poligono de 4 puntos CIERRA: 4 lados");
    }

    /// GARANTIZA que un `path` de tramos rectos se lee y que una CURVA se
    /// reporta en vez de aplanarse en silencio. Aplanar una Bezier inventaria
    /// pliegues que el autor no dibujo, y el motor de este proyecto no pliega
    /// curvas.
    #[test]
    fn un_path_recto_se_lee_y_una_curva_se_reporta() {
        let recto = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <path d="M 0 0 L 1 0 L 1 1 Z" stroke="#ff0000"/>
        </svg>"##;
        let out = parse(recto).expect("importa");
        assert_eq!(out.cp.creases.len(), 3, "M-L-L-Z son 3 rectas (la Z cierra)");
        assert!(out.notes.is_empty(), "sin curvas no hay nada que avisar: {:?}", out.notes);

        let curvo = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <path d="M 0 0 L 1 0" stroke="#ff0000"/>
            <path d="M 0 0 C 0.5 1 1 1 1 0" stroke="#ff0000"/>
        </svg>"##;
        let out = parse(curvo).expect("la recta entra aunque haya una curva");
        assert_eq!(out.cp.creases.len(), 1, "solo la recta");
        assert!(
            out.notes.iter().any(|n| matches!(n, SvgNote::CurvedPath { .. })),
            "la curva se DICE: {:?}",
            out.notes
        );
    }

    /// GARANTIZA que el TRAZO distingue montana de valle cuando el color no lo
    /// hace. Es la convencion de los patrones de libro —montana solida, valle
    /// discontinuo, ambos negros— y la misma que usa el perfil de Impresion de
    /// este proyecto, que hasta ahora solo sabia avisar de que no podia leerlo.
    ///
    /// El guion tiene PRECEDENCIA sobre el negro: un contorno de papel jamas se
    /// dibuja discontinuo, asi que un trazo negro a rayas es un valle, no un
    /// borde.
    #[test]
    fn el_guion_distingue_valle_cuando_el_color_no() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <polygon points="0,0 4,0 4,4 0,4" stroke="#000000"/>
            <line x1="1" y1="0" x2="1" y2="4" stroke="#000000"/>
            <line x1="3" y1="0" x2="3" y2="4" stroke="#000000" stroke-dasharray="0.4 0.2"/>
        </svg>"##;
        let out = parse(svg).expect("importa");
        let cuenta =
            |a: CreaseAssignment| out.cp.creases.iter().filter(|c| c.assignment == a).count();
        assert_eq!(cuenta(CreaseAssignment::Valley), 1, "el trazo discontinuo es un VALLE");
        assert!(
            !out.notes.iter().any(|n| matches!(n, SvgNote::AllBlack)),
            "con un valle leido ya no procede avisar de patron todo negro: {:?}",
            out.notes
        );
    }

    /// GARANTIZA los DOS convenios de color por PROXIMIDAD, no por igualdad: el
    /// rojo puro `#ff0000` de Origami Simulator y el `#d94033` de la leyenda de
    /// ORIPA que usa el export de este proyecto. Con comparacion exacta, el
    /// importador rechazaria sus propios ficheros.
    #[test]
    fn los_dos_convenios_de_rojo_son_montana() {
        for color in ["#ff0000", "#d94033", "red", "rgb(255,0,0)"] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg"><line x1="0" y1="0" x2="1" y2="0" stroke="{color}"/></svg>"#
            );
            let out = parse(&svg).expect("un SVG con una recta roja importa");
            assert_eq!(out.cp.creases.len(), 1, "color {color}");
            assert_eq!(out.cp.creases[0].assignment, CreaseAssignment::Mountain, "color {color}");
        }
    }
    // ---- F2.8 / F2.9: avisos de contenido (imagen, opacidad) ---------------

    /// GARANTIZA F2-6: un SVG que solo trae una imagen NO es `NoSegments`:
    /// es una foto envuelta en XML, y el mensaje lo dice.
    #[test]
    fn svg_solo_imagen_es_embedded_image_only() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
            <image href="data:image/png;base64,AAAA" width="10" height="10"/>
        </svg>"##;
        let err = parse(svg).expect_err("no hay patron");
        assert_eq!(err, SvgError::EmbeddedImageOnly { count: 1 });
        assert!(err.to_string().contains("imagen"), "{err}");
    }

    /// GARANTIZA que el elemento `image` se cuenta con prefijo de espacio de
    /// nombres y con el atributo `xlink:href` de los SVG antiguos.
    #[test]
    fn imagen_con_prefijo_y_xlink_se_cuenta() {
        let svg = r##"<s:svg xmlns:s="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
            <s:image xlink:href="data:image/png;base64,AAAA"/>
            <s:image xlink:href="data:image/png;base64,BBBB"/>
        </s:svg>"##;
        assert_eq!(
            parse(svg).expect_err("solo imagenes"),
            SvgError::EmbeddedImageOnly { count: 2 }
        );
    }

    /// GARANTIZA: rectas + imagen importa y avisa de que la imagen se ignora.
    #[test]
    fn rectas_mas_imagen_importa_y_avisa() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <image href="data:image/png;base64,AAAA"/>
            <line x1="0" y1="0" x2="1" y2="0" stroke="#ff0000"/>
        </svg>"##;
        let out = parse(svg).expect("importa");
        assert_eq!(out.cp.creases.len(), 1);
        assert_eq!(out.content_notes, vec![SvgContentNote::EmbeddedImage { count: 1 }]);
    }

    /// GARANTIZA I1: sin imagen ni opacidad, `content_notes` esta vacio y el
    /// import es el de siempre.
    #[test]
    fn sin_imagen_ni_opacidad_no_hay_content_notes() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <line x1="0" y1="0" x2="1" y2="0" stroke="#ff0000"/>
        </svg>"##;
        assert!(parse(svg).expect("importa").content_notes.is_empty());
    }

    /// Una linea roja con el atributo o la declaracion de opacidad dados.
    fn con_opacidad(atributos: &str) -> Result<SvgOutcome, SvgError> {
        parse(&format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg">
                <line x1="0" y1="0" x2="1" y2="0" stroke="#ff0000" {atributos}/>
            </svg>"##
        ))
    }

    /// GARANTIZA F2-7: la opacidad < 1 en un pliegue de montana se avisa, por
    /// atributo `opacity`, `stroke-opacity` o dentro de `style`; con numero o %.
    #[test]
    fn opacidad_parcial_se_avisa_en_todas_sus_formas() {
        for atributos in [
            r#"opacity="0.5""#,
            r#"stroke-opacity="0.25""#,
            r#"style="stroke-opacity:50%""#,
            r#"style="fill:none; opacity: 0.5""#,
            r#"opacity="50%""#,
        ] {
            let out = con_opacidad(atributos).expect("importa");
            assert_eq!(
                out.content_notes,
                vec![SvgContentNote::OpacityIgnored { count: 1 }],
                "{atributos}"
            );
            assert_eq!(out.cp.creases[0].assignment, CreaseAssignment::Mountain);
        }
    }

    /// GARANTIZA: opacidad 1 (o ausente) no avisa.
    #[test]
    fn opacidad_total_no_se_avisa() {
        for atributos in
            [r#"opacity="1""#, r#"stroke-opacity="1.0""#, r#"style="opacity:100%""#, ""]
        {
            let out = con_opacidad(atributos).expect("importa");
            assert!(out.content_notes.is_empty(), "{atributos}: {:?}", out.content_notes);
        }
    }

    /// GARANTIZA: se cuenta UN aviso por pliegue (elemento), tomando el minimo
    /// de sus opacidades.
    #[test]
    fn opacidad_cuenta_elementos_con_el_minimo() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <line x1="0" y1="0" x2="1" y2="0" stroke="#ff0000" opacity="0.5" stroke-opacity="1"/>
            <line x1="0" y1="1" x2="1" y2="1" stroke="#0000ff" stroke-opacity="0.2"/>
            <line x1="0" y1="2" x2="1" y2="2" stroke="#0000ff"/>
        </svg>"##;
        let out = parse(svg).expect("importa");
        assert_eq!(out.content_notes, vec![SvgContentNote::OpacityIgnored { count: 2 }]);
    }

    /// GARANTIZA: la opacidad de un elemento que NO es montana/valle (el
    /// borde negro) no se avisa: no es un angulo de plegado.
    #[test]
    fn opacidad_de_un_borde_no_se_avisa() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <line x1="0" y1="0" x2="1" y2="0" stroke="#000000" opacity="0.5"/>
            <line x1="0" y1="1" x2="1" y2="1" stroke="#ff0000"/>
        </svg>"##;
        assert!(parse(svg).expect("importa").content_notes.is_empty());
    }

    /// LIMITE DECLARADO (S): la opacidad de un grupo ancestro no se considera.
    #[test]
    fn opacidad_de_un_grupo_ancestro_no_se_avisa() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg">
            <g opacity="0.5"><line x1="0" y1="0" x2="1" y2="0" stroke="#ff0000"/></g>
        </svg>"##;
        assert!(parse(svg).expect("importa").content_notes.is_empty());
    }

    #[test]
    fn los_avisos_de_contenido_del_svg_se_dicen_en_texto() {
        let t = SvgContentNote::EmbeddedImage { count: 3 }.text();
        assert!(t.contains('3') && t.contains("imagen"), "{t}");
        let t = SvgContentNote::OpacityIgnored { count: 2 }.text();
        assert!(t.contains('2') && t.contains("opacidad"), "{t}");
    }
}
