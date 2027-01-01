//! Import PDF VECTORIAL → `CreasePattern`.
//!
//! Es el formato en que la comunidad distribuye patrones de verdad: Robert Lang
//! publica los suyos SOLO como PDF, sin imagen, y los recursos de referencia
//! enlazan `.pdf`. Y a diferencia de una imagen, un PDF vectorial trae
//! geometria EXACTA: aqui no se adivina nada.
//!
//! ## El guion manda sobre el color
//!
//! Medido sobre un PDF real de Lang (17 KB, 528 `m`, 530 `l`, 454 `S`): sus
//! trazos son VERDE y MARRON, no rojo y azul, y lo que distingue montana de
//! valle son sus 303 operadores `d` — el patron de discontinuidad.
//!
//! Asi que la clasificacion es: si el color cae en la leyenda conocida (la de
//! ORIPA o la de Origami Simulator), manda el color; si no, decide el GUION —
//! continuo es montana, discontinuo es valle. Ese mismo criterio es el que
//! permite leer los patrones en blanco y negro de los libros, y el que cierra
//! el agujero del perfil de Impresion de [`crate::pdf`].
//!
//! ## Limites DECLARADOS
//!
//! - **Un PDF que envuelve un ESCANEO no es vectorial.** Se detecta (no hay
//!   operadores de dibujo) y se rechaza con su motivo, en vez de devolver un
//!   patron vacio.
//! - **Las curvas (`c`, `v`, `y`) entran como cadenas de tramos cortos**, igual
//!   que en [`crate::svg_import`], y se dice ([`crate::curves`]).
//! - **El eje `y` NO se invierte.** El origen del PDF ya esta abajo a la
//!   izquierda, como el del documento — por eso [`crate::pdf`] es el unico
//!   export que no emite un volteo.

use std::io::Read;

use engine::assignment::role::CreaseRole;
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Vertex};

use crate::conventions::{self, Convention, Hue};
use crate::curves::{self, Cubic, Drawn};
use crate::dashes::{self, Stroke};
use crate::paper_edge;

use crate::raster_import::Image;
use crate::svg_import::Affine;

/// Resultado de [`parse_pdf`]: el patron crudo y los avisos que la UI debe
/// mostrar. Sin caras — el editor las re-deriva con `planarize`.
#[derive(Debug)]
pub struct PdfOutcome {
    pub cp: CreasePattern,
    /// El ROL de cada pliegue, en paralelo a `cp.creases` (uno por pliegue). Clasificar no
    /// toca la asignación ni la geometría: es información añadida.
    pub roles: Vec<CreaseRole>,
    pub notes: Vec<PdfNote>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PdfNote {
    /// `count` pliegue(s) CURVOS, que entran como cadenas de tramos cortos.
    CurvedCreases { count: usize },
    /// `count` curva(s) que no son pliegues: diminutas o negras sueltas (un logotipo).
    CurvesIgnored { count: usize },
    /// Trazos negros CONTINUOS del interior reclasificados como MONTANA: el
    /// fichero usa el convenio del guion y un contorno de papel son cuatro
    /// lados, no ciento setenta. Se dice porque es una interpretacion, no un
    /// dato del fichero.
    SolidBlackAsMountain { count: usize },
    /// El fichero usa el convenio del GUION pero no salio ninguna montana: los
    /// trazos negros continuos se leyeron como borde y alguno podria ser una
    /// montana. El negro continuo es ambiguo y eso se dice, no se adivina.
    DashConvention,
    /// Extremos sueltos PEGADOS al trazo vecino por estar a una distancia
    /// despreciable: imprecision de dibujo, no huecos del patron. Se dice
    /// cuantos, porque mover geometria ajena no puede ser invisible.
    HealedGaps { count: usize },
    /// Trazos negros CERRADOS que no envuelven al patron: no son el contorno
    /// del papel (un logotipo, un sello). Se ignoran y el papel se infiere de
    /// la caja envolvente.
    BorderIgnored { count: usize },
    /// Trazos en GRIS NEUTRO importados como REFERENCIA (`Flat` con rol `Reference`): son lineas
    /// de construccion, no pliegues. No pliegan ni entran en el calculo hasta que el usuario
    /// acepte promoverlos; antes se tiraban. Se dice cuantos.
    AuxiliaryAsReference { count: usize },
    /// Trazos RECORTADOS hasta el vertice por el que pasaban: se dibujaron mas
    /// largos de lo debido y asomaban por el otro lado. Se dice cuantos y cuanto
    /// era el rabillo mas largo, porque recortar es borrar dibujo del autor.
    TrimmedOvershoot { count: usize, longest: f64 },
    /// Trazos PARTIDOS para que un extremo que muere sobre ellos comparta
    /// vertice de verdad. Se dice cuantos: cambia la topologia del dibujo, y
    /// callarlo seria soldar el patron del usuario a sus espaldas.
    WeldedTJunction { count: usize },
    /// Trazos de borde PODADOS por tener un extremo libre: anotaciones, firmas
    /// o pies de pagina. Se dice cuantos, porque podar es destruir geometria y
    /// callarlo seria decidir por el usuario.
    PrunedAnnotation { count: usize },
    /// Vertices FUNDIDOS con otro a un pelo: el mismo punto del patron dibujado
    /// dos veces, con un salto de imprecision. Se dice cuantos y cuanto se movio
    /// el mas desplazado (`longest`, en unidades del dibujo).
    MergedNearbyVertices { count: usize, longest: f64 },
    /// Trazos PARTIDOS en un vertice que caia a un pelo de ellos sin tocarlos.
    /// `longest` es lo que hubo que mover el trazo para que pasara por el vertice.
    SplitAtNearbyVertex { count: usize, longest: f64 },
    /// Lineas GRISES auxiliares que parten de un vertice que BLOQUEA el plegado
    /// (grado 3 sin par colineal). No se convierten en pliegue —seria inventarlo—
    /// pero se dice donde estan, para que el usuario decida.
    AuxiliaryAtBlockingVertex { positions: Vec<(f64, f64)> },
    /// La asignacion LEIDA no es monte/valle: de los `degree_four` vertices
    /// interiores de grado 4 (contados tras partir los cruces), solo
    /// `maekawa_ok` cumplen Maekawa (3-1). Pasa cuando el fichero colorea por
    /// otra cosa —la coloracion ESTRUCTURAL de Lang: crestas, bisagras, ejes—:
    /// cada recta conserva su color de punta a punta y cada cruce sale 2-2 o
    /// 4-0 con cualquier lectura. La asignacion queda como estaba, pero se dice
    /// que no es del autor: el fichero solo trae la estructura.
    AssignmentNotMountainValley { degree_four: usize, maekawa_ok: usize },
    /// `count` lineas discontinuas que venian deshechas en rayas sueltas.
    JoinedDashes { count: usize },
    /// Lo discontinuo es valle y no habia ningun monte: `count` trazos continuos que por su color
    /// serian valle son montes.
    SolidAsMountain { count: usize },
    /// Dibujo en negro y gris en el que el negro solo no cierra: `count` trazos grises son valles.
    GrayAsValley { count: usize },
    /// El papel no estaba dibujado: es la silueta del dibujo.
    PaperFromSilhouette,
    /// `count` puntas de pliegue que el autor acababa justo antes del borde, alargadas hasta el.
    ReachedEdge { count: usize },
    /// `count` pliegues dibujados un poco mas alla del papel, cortados en el borde.
    TrimmedAtEdge { count: usize },
}

#[derive(Debug, Clone, PartialEq)]
pub enum PdfError {
    /// No hay ni un operador de dibujo: es un PDF que envuelve un ESCANEO o
    /// solo texto. Se rechaza con su motivo en vez de devolver un patron vacio.
    NoVectorContent,
}

impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PdfError::NoVectorContent => write!(
                f,
                "el PDF no contiene dibujo vectorial (si envuelve un escaneo, no hay geometria que leer)"
            ),
        }
    }
}

/// La leyenda de color, en 0..1 como la escribe un PDF. Solo los colores de los
/// DOS convenios conocidos; cualquier otro cae al criterio del guion.
const LEGEND: &[((f64, f64, f64), CreaseAssignment)] = &[
    ((1.0, 0.0, 0.0), CreaseAssignment::Mountain),
    ((0.851, 0.251, 0.200), CreaseAssignment::Mountain),
    ((0.0, 0.0, 1.0), CreaseAssignment::Valley),
    ((0.200, 0.451, 0.902), CreaseAssignment::Valley),
    // El azul de la paleta de fabrica de Illustrator, `#2e3192`.
    ((0.180, 0.192, 0.573), CreaseAssignment::Valley),
    // El NEGRO es el contorno del papel en la leyenda de ORIPA. Ojo: en un
    // patron de libro en blanco y negro, el negro continuo es una MONTANA —
    // por eso el perfil de Impresion es ambiguo y se avisa aparte.
    ((0.0, 0.0, 0.0), CreaseAssignment::Border),
];

/// Tolerancia de color, en la misma escala 0..1.
const COLOR_TOLERANCE: f64 = 0.35;

/// Un segmento ya clasificado: sus extremos y su asignacion.
/// Extremos, asignacion leida y clase de COLOR del trazo (de ella sale su rol).
type ColoredSeg = ((f64, f64), (f64, f64), CreaseAssignment, Hue);
/// Lo que dice el trazo de una curva.
type Meaning = (CreaseAssignment, Hue);

/// Estado grafico que nos interesa: la matriz, el color y si el trazo es
/// discontinuo.
#[derive(Debug, Clone, Copy, PartialEq)]
struct State {
    ctm: Affine,
    color: (f64, f64, f64),
    dashed: bool,
}

/// Un token del content stream.
#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num(f64),
    /// Un array `[...]`: solo interesa si esta VACIO (trazo continuo) o no.
    Array(bool),
    /// Un operador, o un nombre `/X` que se ignora.
    Op(String),
}

/// Parte un content stream en tokens. Se ignoran comentarios y cadenas: un
/// patron es dibujo, y el texto que pueda llevar no aporta geometria.
fn tokenize(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    let mut buf = String::new();
    let flush = |buf: &mut String, out: &mut Vec<Token>| {
        if buf.is_empty() {
            return;
        }
        match buf.parse::<f64>() {
            Ok(n) => out.push(Token::Num(n)),
            Err(_) => out.push(Token::Op(std::mem::take(buf))),
        }
        buf.clear();
    };
    while let Some(c) = chars.next() {
        match c {
            _ if c.is_whitespace() => flush(&mut buf, &mut out),
            '[' => {
                flush(&mut buf, &mut out);
                let mut vacio = true;
                for d in chars.by_ref() {
                    if d == ']' {
                        break;
                    }
                    if !d.is_whitespace() {
                        vacio = false;
                    }
                }
                out.push(Token::Array(vacio));
            }
            '(' => {
                // Cadena de texto: se salta entera.
                flush(&mut buf, &mut out);
                let mut depth = 1;
                for d in chars.by_ref() {
                    match d {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => buf.push(c),
        }
    }
    flush(&mut buf, &mut out);
    out
}

/// Un trazo GRIS —poco saturado y de luminosidad media— es una linea AUXILIAR,
/// no un pliegue. Lo dice la leyenda de la comunidad («gray lines represent
/// auxiliary lines») y lo emite este mismo proyecto: el perfil de Color pinta las
/// auxiliares en #738c9e.
///
/// Los umbrales estan MEDIDOS contra los colores que hay que separar, no elegidos
/// a ojo. Saturacion (max-min de los canales): auxiliar de este proyecto 0,17;
/// gris al 50 % del `dragon_drop` 0,00; y el MARRON de Lang, que si es pliegue,
/// 0,29. El corte en 0,20 deja margen por los dos lados. La luminosidad excluye
/// el negro (contorno del papel) y el blanco (invisible).
fn es_auxiliar(state: &State) -> bool {
    let (r, g, b) = state.color;
    let luminosidad = (r + g + b) / 3.0;
    !conventions::is_coloured(state.color) && (0.15..=0.85).contains(&luminosidad)
}

/// Un trazo y su aspecto: el color y si es discontinuo.
type Tinta = ((f64, f64, f64), bool);

/// Que significa cada aspecto en ESTE dibujo. El color y el guion dicen casi siempre lo mismo;
/// donde no, decide lo que tiene sentido para el dibujo entero.
struct Lectura {
    /// Hay valles a rayas y ningun monte: lo continuo de color es monte.
    continuo_es_monte: bool,
    /// Solo hay negro y gris, y el negro solo no cierra: el gris es valle.
    gris_es_valle: bool,
}

impl Lectura {
    fn de(trazos: &[Stroke<Tinta>]) -> Lectura {
        let estado = |t: &Tinta| State { ctm: Affine::IDENTITY, color: t.0, dashed: t.1 };
        let pliegues = || trazos.iter().map(|t| estado(&t.style)).filter(|s| !es_auxiliar(s));
        let hay = |k: CreaseAssignment, rayas: bool| {
            pliegues().any(|s| s.dashed == rayas && classify(&s) == k)
        };
        use CreaseAssignment::{Mountain, Valley};
        let continuo_es_monte = hay(Valley, true) && hay(Valley, false) && !hay(Mountain, false);
        let solo_negro = pliegues().all(|s| !s.dashed && classify(&s) == CreaseAssignment::Border);
        Lectura { continuo_es_monte, gris_es_valle: solo_negro && negro_en_el_aire(trazos) }
    }

    /// Lo que significa un trazo; `None` = linea de construccion.
    fn clase(&self, (color, dashed): Tinta) -> Option<Meaning> {
        let st = State { ctm: Affine::IDENTITY, color, dashed };
        if es_auxiliar(&st) {
            return self.gris_es_valle.then_some((CreaseAssignment::Valley, Hue::Gray));
        }
        let kind = match classify(&st) {
            CreaseAssignment::Valley if self.continuo_es_monte && !dashed => {
                CreaseAssignment::Mountain
            }
            kind => kind,
        };
        Some((kind, Hue::from_rgb(color)))
    }
}

/// ¿El negro necesita al gris? Un patron dibujado entero en negro cierra por si mismo, y el gris
/// que lleve es construccion. Si muchas puntas negras acaban justo donde empieza una gris, las dos
/// son pliegues.
fn negro_en_el_aire(trazos: &[Stroke<Tinta>]) -> bool {
    let puntas = |gris: bool| {
        (trazos.iter())
            .filter(move |t| {
                es_auxiliar(&State { ctm: Affine::IDENTITY, color: t.style.0, dashed: t.style.1 })
                    == gris
            })
            .flat_map(|t| {
                let curvas = t.drawn.curves.iter().flat_map(|c| [c[0][0], c[c.len() - 1][3]]);
                t.drawn.lines.iter().flat_map(|l| [l.0, l.1]).chain(curvas)
            })
    };
    let (lo, hi) = curves::bounds(puntas(false).chain(puntas(true)));
    let paso = 1e-3 * (hi.0 - lo.0).max(hi.1 - lo.1);
    let casilla = |p: (f64, f64)| ((p.0 / paso).round() as i64, (p.1 / paso).round() as i64);
    let mut negras: std::collections::HashMap<(i64, i64), usize> = Default::default();
    for p in puntas(false) {
        *negras.entry(casilla(p)).or_default() += 1;
    }
    let grises: std::collections::HashSet<(i64, i64)> = puntas(true)
        .map(casilla)
        .flat_map(|(x, y)| (x - 1..=x + 1).flat_map(move |i| (y - 1..=y + 1).map(move |j| (i, j))))
        .collect();
    let sueltas: Vec<_> = negras.iter().filter(|(_, n)| **n == 1).map(|(p, _)| p).collect();
    let en_gris = sueltas.iter().filter(|p| grises.contains(p)).count();
    sueltas.len() * 4 >= negras.len() && !sueltas.is_empty() && en_gris * 5 >= sueltas.len() * 4
}

/// Que pliegue representa un trazo: manda el COLOR si cae en la leyenda, y si
/// no decide el GUION. Es lo que exige un PDF real de Lang, cuyos trazos son
/// verde y marron y se distinguen por la discontinuidad.
fn classify(state: &State) -> CreaseAssignment {
    // El GUION manda sobre el color, tambien sobre el negro: un contorno de
    // papel jamas se dibuja discontinuo. Sin esta precedencia, el valle negro
    // a rayas del perfil de Impresion entraria como borde.
    if state.dashed {
        return CreaseAssignment::Valley;
    }
    let (r, g, b) = state.color;
    let cerca = LEGEND
        .iter()
        .map(|&(c, a)| {
            let d = (r - c.0).powi(2) + (g - c.1).powi(2) + (b - c.2).powi(2);
            (d, a)
        })
        .filter(|(d, _)| *d <= COLOR_TOLERANCE * COLOR_TOLERANCE)
        .min_by(|x, y| x.0.total_cmp(&y.0));
    if let Some((_, a)) = cerca {
        return a;
    }
    if state.dashed {
        CreaseAssignment::Valley
    } else {
        CreaseAssignment::Mountain
    }
}

/// Los content streams de un PDF, descomprimidos cuando hace falta.
///
/// No se recorre la tabla de referencias cruzadas a proposito: para leer dibujo
/// basta con barrer los streams, y un `xref` roto —que abunda en ficheros
/// reales— dejaria fuera un PDF perfectamente legible.
///
/// Lo que si se respeta es la pagina partida en varios streams (`/Contents [11 0 R 12 0 R ...]`,
/// lo que escribe Acrobat): son UNO solo, y el color de uno sigue en el siguiente.
fn content_streams(bytes: &[u8]) -> Vec<String> {
    let mut out: Vec<(Option<u32>, String)> = Vec::new();
    let mut i = 0;
    while let Some(p) = find(bytes, b"stream", i) {
        let mut start = p + b"stream".len();
        if bytes.get(start) == Some(&b'\r') {
            start += 1;
        }
        if bytes.get(start) == Some(&b'\n') {
            start += 1;
        }
        let Some(end) = find(bytes, b"endstream", start) else { break };
        let raw = &bytes[start..end];
        let objeto = bytes[i..p].windows(4).rposition(|w| w == b" obj").and_then(|k| {
            let antes = String::from_utf8_lossy(&bytes[(i + k).saturating_sub(24)..i + k]);
            let mut numeros = antes.rsplit(|c: char| !c.is_ascii_digit());
            numeros.nth(1)?.parse().ok()
        });
        let mut inflated = Vec::new();
        let texto = if flate2::read::ZlibDecoder::new(raw).read_to_end(&mut inflated).is_ok() {
            String::from_utf8_lossy(&inflated).into_owned()
        } else {
            String::from_utf8_lossy(raw).into_owned()
        };
        out.push((objeto, texto));
        i = end + b"endstream".len();
    }
    // El diccionario de la pagina puede ir a la vista o dentro de un stream de objetos.
    let mut partidas: Vec<Vec<u32>> = paginas_partidas(&String::from_utf8_lossy(bytes));
    partidas.extend(out.iter().flat_map(|(_, t)| paginas_partidas(t)).collect::<Vec<_>>());
    for pagina in partidas {
        let sitio = |n: &u32| out.iter().position(|(o, _)| *o == Some(*n));
        let partes: Vec<usize> = pagina.iter().filter_map(sitio).collect();
        let Some(&primera) = partes.iter().min() else { continue };
        let seguido = partes.iter().map(|&k| out[k].1.as_str()).collect::<Vec<_>>().join("\n");
        let sobran: Vec<u32> = pagina;
        out[primera] = (None, seguido);
        out.retain(|(o, _)| o.is_none_or(|n| !sobran.contains(&n)));
    }
    out.into_iter().map(|(_, t)| t).collect()
}

/// Los objetos de cada `/Contents [ ... ]` con mas de un stream, en su orden.
fn paginas_partidas(texto: &str) -> Vec<Vec<u32>> {
    (texto.split("/Contents").skip(1))
        .filter_map(|resto| {
            let lista = resto.trim_start().strip_prefix('[')?;
            let lista = &lista[..lista.find(']')?];
            let numeros: Vec<&str> = lista.split_whitespace().collect();
            let objetos: Option<Vec<u32>> = (numeros.chunks(3))
                .map(|r| if let [n, _, "R"] = r { n.parse().ok() } else { None })
                .collect();
            objetos.filter(|o| o.len() > 1)
        })
        .collect()
}

/// Lo mas grande que se lee de una imagen incrustada, en bytes: 40 millones de puntos en color.
const MAX_IMAGE: usize = 120_000_000;

/// La mayor imagen SIN PERDIDA que lleva dentro el PDF (8 bits por canal, gris o RGB, sin predictor):
/// asi envuelven un patron las herramientas que exportan desde una captura.
pub(crate) fn embedded_image(bytes: &[u8]) -> Option<Image> {
    let mut best: Option<Image> = None;
    let mut i = 0;
    while let Some(p) = find(bytes, b"stream", i) {
        let end = find(bytes, b"endstream", p)?;
        // El diccionario va justo antes, desde el `obj` que abre el objeto.
        let from = bytes[i..p].windows(4).rposition(|w| w == b" obj").map_or(i, |k| i + k);
        let dict = String::from_utf8_lossy(&bytes[from..p]);
        i = end + b"endstream".len();
        let number = |key: &str| -> Option<usize> {
            let rest = dict[dict.find(key)? + key.len()..].trim_start();
            rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())].parse().ok()
        };
        let packed: String = dict.split_whitespace().collect();
        let plain = packed.contains("/Subtype/Image")
            && (packed.contains("/Filter/FlateDecode") || packed.contains("/Filter[/FlateDecode]"))
            && !packed.contains("/Predictor")
            && number("/BitsPerComponent") == Some(8);
        let (Some(width), Some(height)) = (number("/Width"), number("/Height")) else { continue };
        let size = width.saturating_mul(height);
        if !plain || size == 0 || size.saturating_mul(3) > MAX_IMAGE {
            continue;
        }
        if best.as_ref().is_some_and(|b| b.width * b.height >= size) {
            continue;
        }
        let start = p + b"stream".len();
        let skip = bytes[start..end].iter().take_while(|b| matches!(b, b'\r' | b'\n')).count();
        let mut data = Vec::new();
        let packed = flate2::read::ZlibDecoder::new(&bytes[start + skip..end]);
        if packed.take(3 * size as u64 + 1).read_to_end(&mut data).is_err() {
            continue;
        }
        let channels = data.len() / size;
        if data.len() != size * channels || !matches!(channels, 1 | 3) {
            continue; // paleta, CMYK o datos a medias: no se adivina
        }
        let rgba = data
            .chunks_exact(channels)
            .flat_map(|c| [c[0], c[channels / 2], c[channels - 1], 255])
            .collect();
        best = Some(Image { width, height, rgba });
    }
    best
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from >= haystack.len() {
        return None;
    }
    haystack[from..].windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

/// Importa un PDF vectorial como `CreasePattern`. Ver los limites del modulo.
/// Proyecta `p` sobre el segmento `a`-`b`: devuelve el punto mas cercano y la
/// distancia. Se usa en dos sitios porque en un PDF los CRUCES NO SON
/// VERTICES, y la unica forma de saber si un extremo muere sobre otro trazo es
/// medir contra el SEGMENTO, no contra sus puntas.
fn proyectar(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> ((f64, f64), f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t =
        if l2 <= 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) };
    let q = (a.0 + t * dx, a.1 + t * dy);
    (q, ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt())
}

pub fn parse_pdf(bytes: &[u8]) -> Result<PdfOutcome, PdfError> {
    let mut notes: Vec<PdfNote> = Vec::new();
    let mut auxiliares_segs: Vec<((f64, f64), (f64, f64))> = Vec::new();
    let mut segments: Vec<ColoredSeg> = Vec::new();
    // Las curvas, con lo que significa su trazo; `None` = auxiliar.
    let mut curvas: Vec<(Vec<Cubic>, Option<Meaning>)> = Vec::new();
    let mut trazos: Vec<Stroke<Tinta>> = Vec::new();
    let mut vio_dibujo = false;

    for stream in content_streams(bytes) {
        let tokens = tokenize(&stream);
        let mut st = State { ctm: Affine::IDENTITY, color: (0.0, 0.0, 0.0), dashed: false };
        let mut stack: Vec<State> = Vec::new();
        let mut nums: Vec<f64> = Vec::new();
        let mut array_vacio: Option<bool> = None;
        // Subtrazo pendiente: se emite al llegar el operador de TRAZO (`S`),
        // porque un relleno (`f`) no es un pliegue.
        let mut current: Option<(f64, f64)> = None;
        let mut start_point: Option<(f64, f64)> = None;
        let mut pending = Drawn::default();
        // CONTENIDO MARCADO: una pila con un `bool` por secuencia abierta (`BMC`/`BDC` … `EMC`),
        // cierto si esta dentro de la LEYENDA de nuestro propio export ([`crate::pdf::LEGEND_TAG`]).
        // Sus muestras de trazo no son pliegues. Solo cuenta esa etiqueta: el contenido marcado de
        // un PDF ajeno se lee igual que siempre.
        let mut marcado: Vec<bool> = Vec::new();
        let mut previo: Option<String> = None;

        for t in tokens {
            match t {
                Token::Num(n) => nums.push(n),
                Token::Array(vacio) => array_vacio = Some(vacio),
                Token::Op(op) => {
                    let en_leyenda = marcado.last() == Some(&true);
                    match op.as_str() {
                        "BMC" | "BDC" => {
                            let propia = op == "BMC"
                                && previo.as_deref().and_then(|p| p.strip_prefix('/'))
                                    == Some(crate::pdf::LEGEND_TAG);
                            marcado.push(en_leyenda || propia);
                        }
                        "EMC" => {
                            marcado.pop();
                        }
                        "s" | "S" if en_leyenda => {
                            pending = Drawn::default();
                            current = None;
                            start_point = None;
                        }
                        "q" => stack.push(st),
                        "Q" => {
                            if let Some(s) = stack.pop() {
                                st = s;
                            }
                        }
                        "cm" if nums.len() >= 6 => {
                            let v = &nums[nums.len() - 6..];
                            st.ctm = st.ctm.compose(Affine {
                                a: v[0],
                                b: v[1],
                                c: v[2],
                                d: v[3],
                                e: v[4],
                                f: v[5],
                            });
                        }
                        "d" => st.dashed = array_vacio == Some(false),
                        "RG" | "SC" | "SCN" if nums.len() >= 3 => {
                            let v = &nums[nums.len() - 3..];
                            st.color = (v[0], v[1], v[2]);
                        }
                        // Un solo numero es un gris: asi escribe el negro macOS (`/Cs2 CS 0 SC`).
                        // `SCN` no: ahi puede ser una tinta, y entonces 1 es lleno y no blanco.
                        "SC" if nums.len() == 1 => st.color = (nums[0], nums[0], nums[0]),
                        "G" | "g" if !nums.is_empty() => {
                            let g = nums[nums.len() - 1];
                            st.color = (g, g, g);
                        }
                        // CMYK. NO es un extra: el `dragon_drop` de Lang no trae
                        // ni un color RGB —cero `RG`, cero `G`— y pinta sus 305
                        // tramos con `K`. Sin esto todo entra negro y la
                        // asignacion se inventa.
                        "K" | "k" if nums.len() >= 4 => {
                            let v = &nums[nums.len() - 4..];
                            let canal = |x: f64| ((1.0 - x) * (1.0 - v[3])).clamp(0.0, 1.0);
                            st.color = (canal(v[0]), canal(v[1]), canal(v[2]));
                        }
                        "m" if nums.len() >= 2 => {
                            let p = st.ctm.apply((nums[nums.len() - 2], nums[nums.len() - 1]));
                            current = Some(p);
                            start_point = Some(p);
                            vio_dibujo = true;
                        }
                        "l" if nums.len() >= 2 => {
                            let p = st.ctm.apply((nums[nums.len() - 2], nums[nums.len() - 1]));
                            if let Some(a) = current {
                                pending.lines.push((a, p));
                            }
                            current = Some(p);
                            vio_dibujo = true;
                        }
                        "c" | "v" | "y" => {
                            let v: Vec<(f64, f64)> =
                                nums.chunks_exact(2).map(|p| st.ctm.apply((p[0], p[1]))).collect();
                            let to = v.last().copied();
                            if let Some(a) = current {
                                // `v` repite el punto de partida como control, e `y` el de llegada.
                                match (op.as_str(), &v[..]) {
                                    ("c", &[.., p, q, b]) => pending.cubic([a, p, q, b]),
                                    ("v", &[.., q, b]) => pending.cubic([a, a, q, b]),
                                    ("y", &[.., p, b]) => pending.cubic([a, p, b, b]),
                                    _ => {}
                                }
                            }
                            current = to.or(current);
                            vio_dibujo = true;
                        }
                        "re" if nums.len() >= 4 => {
                            let v = &nums[nums.len() - 4..];
                            let (x, y, w, h) = (v[0], v[1], v[2], v[3]);
                            let esquinas = [
                                st.ctm.apply((x, y)),
                                st.ctm.apply((x + w, y)),
                                st.ctm.apply((x + w, y + h)),
                                st.ctm.apply((x, y + h)),
                            ];
                            for k in 0..4 {
                                pending.lines.push((esquinas[k], esquinas[(k + 1) % 4]));
                            }
                            vio_dibujo = true;
                        }
                        "h" => {
                            if let (Some(a), Some(s)) = (current, start_point) {
                                if a != s {
                                    pending.lines.push((a, s));
                                }
                            }
                            current = start_point;
                        }
                        "s" | "S" => {
                            if op == "s" {
                                if let (Some(a), Some(s)) = (current, start_point) {
                                    if a != s {
                                        pending.lines.push((a, s));
                                    }
                                }
                            }
                            let drawn = std::mem::take(&mut pending);
                            // Lo BLANCO no se ve: es un fondo o un recuadro de pagina.
                            let (r, g, b) = st.color;
                            if r.min(g).min(b) < 0.97 {
                                trazos.push(Stroke { drawn, style: (st.color, st.dashed) });
                            }
                            current = None;
                            start_point = None;
                        }
                        // Rellenos y recortes: no son pliegues, se descarta el
                        // trazo pendiente.
                        "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "n" | "W" | "W*" => {
                            pending = Drawn::default();
                            current = None;
                            start_point = None;
                        }
                        _ => {}
                    }
                    if !matches!(op.as_str(), "W" | "W*") {
                        nums.clear();
                        array_vacio = None;
                    }
                    previo = Some(op);
                }
            }
        }
    }

    let unidas = dashes::join(&mut trazos);
    if unidas > 0 {
        notes.push(PdfNote::JoinedDashes { count: unidas });
    }
    let lectura = Lectura::de(&trazos);
    let (mut a_monte, mut a_valle) = (0, 0);
    for Stroke { drawn, style } in trazos {
        let clase = lectura.clase(style);
        if clase.is_some_and(|c| c.1 == Hue::Gray) {
            a_valle += 1;
        } else if lectura.continuo_es_monte
            && clase.is_some_and(|c| c.0 == CreaseAssignment::Mountain)
        {
            a_monte += 1;
        }
        match clase {
            None => auxiliares_segs.extend(drawn.lines),
            Some((kind, hue)) => {
                segments.extend(drawn.lines.into_iter().map(|(a, b)| (a, b, kind, hue)))
            }
        }
        curvas.extend(drawn.curves.into_iter().map(|c| (c, clase)));
    }
    if a_monte > 0 {
        notes.push(PdfNote::SolidAsMountain { count: a_monte });
    }
    if a_valle > 0 {
        notes.push(PdfNote::GrayAsValley { count: a_valle });
    }

    // Las curvas, cuando ya se sabe que las toca.
    {
        let rectas: Vec<_> = segments.iter().map(|s| (s.0, s.1)).collect();
        let negra =
            |c: &Option<(CreaseAssignment, Hue)>| matches!(c, Some((CreaseAssignment::Border, _)));
        let entradas: Vec<(&[Cubic], bool)> =
            curvas.iter().map(|(c, clase)| (&c[..], negra(clase))).collect();
        let (mut pliegues, mut fuera) = (0, 0);
        for (tramos, (_, clase)) in curves::straighten(&entradas, &rectas).into_iter().zip(&curvas)
        {
            match (tramos, clase) {
                (None, _) => fuera += 1,
                (Some(tramos), None) => auxiliares_segs.extend(tramos),
                (Some(tramos), &Some((kind, hue))) => {
                    pliegues += usize::from(kind != CreaseAssignment::Border);
                    segments.extend(tramos.into_iter().map(|(a, b)| (a, b, kind, hue)));
                }
            }
        }
        if pliegues > 0 {
            notes.push(PdfNote::CurvedCreases { count: pliegues });
        }
        if fuera > 0 {
            notes.push(PdfNote::CurvesIgnored { count: fuera });
        }
    }

    // Un escaneo trae a menudo rectangulos de fondo y de recorte: son dibujo, pero no lineas.
    let sin_lineas = segments.is_empty() && auxiliares_segs.is_empty();
    if !vio_dibujo || sin_lineas {
        return Err(PdfError::NoVectorContent);
    }

    // La rejilla de fusion de extremos es RELATIVA al tamano del dibujo. Un PDF
    // real trae microhuecos entre trazos que deberian tocarse —precision de
    // dibujo, no error del patron— y con una rejilla absoluta de 1e-6 sobre un
    // dibujo de 485 unidades no se funden jamas: el patron llega al editor con
    // pliegues colgando a milesimas del borde.
    let escala = {
        let (mut minx, mut maxx, mut miny, mut maxy) =
            (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for (a, b, _, _) in segments.iter() {
            for p in [a, b] {
                minx = minx.min(p.0);
                maxx = maxx.max(p.0);
                miny = miny.min(p.1);
                maxy = maxy.max(p.1);
            }
        }
        ((maxx - minx).max(maxy - miny)).max(f64::MIN_POSITIVE)
    };
    let paso = escala * 1e-5;
    let quantize = move |v: f64| (v / paso).round() as i64;

    // Trazos de longitud DESPRECIABLE fuera. Un PDF ajeno trae restos: tramos
    // de unas millonesimas que no son pliegues sino ruido de generacion. El
    // umbral es RELATIVO al tamano del dibujo, porque un PDF puede venir en
    // puntos, en milimetros o en cualquier escala.
    //
    // No es cosmetica: `editor_core::import` tiene un `assert!` que da por
    // sentado que el CP viene de un generador propio y PANICA con una crease
    // degenerada. Con ficheros ajenos eso deja de ser una suposicion segura.
    {
        let (mut minx, mut maxx, mut miny, mut maxy) =
            (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for (a, b, _, _) in segments.iter() {
            for p in [a, b] {
                minx = minx.min(p.0);
                maxx = maxx.max(p.0);
                miny = miny.min(p.1);
                maxy = maxy.max(p.1);
            }
        }
        let diagonal = ((maxx - minx).powi(2) + (maxy - miny).powi(2)).sqrt();
        let minimo = (diagonal * 1e-6).max(f64::MIN_POSITIVE);
        segments.retain(|(a, b, _, _)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() > minimo);
    }

    // Un PDF DIBUJA REPETIDO: el mismo trazo aparece dos veces porque se pinta
    // en dos pasadas, o porque dos subtrazos comparten un lado. Geometricamente
    // sobra, y aguas abajo no es inocuo: `add_crease` devuelve `Ok(None)` para
    // el duplicado y el `debug_assert!` de `editor_core::import` —que da por
    // sentado que el CP viene de un generador propio— PANICA en modo debug.
    {
        let mut vistos: std::collections::HashSet<((i64, i64), (i64, i64))> =
            std::collections::HashSet::new();
        let clave = |a: &(f64, f64), b: &(f64, f64)| {
            let (mut p, mut q) = ((quantize(a.0), quantize(a.1)), (quantize(b.0), quantize(b.1)));
            if q < p {
                std::mem::swap(&mut p, &mut q);
            }
            (p, q)
        };
        // Un pliegue repasado encima del contorno no es un pliegue: es el contorno.
        let contorno: std::collections::HashSet<_> = (segments.iter())
            .filter(|s| s.2 == CreaseAssignment::Border)
            .map(|s| clave(&s.0, &s.1))
            .collect();
        segments.retain(|(a, b, k, _)| {
            let c = clave(a, b);
            (*k == CreaseAssignment::Border || !contorno.contains(&c)) && vistos.insert(c)
        });
    }

    // PODA de anotaciones. Un PDF de patron trae mas cosas que el patron: la
    // firma del autor, un pie, un titulo. Medido en un PDF real de Lang, su
    // firma va en NEGRO, cae en la clase borde y hace dos destrozos: estira el
    // papel casi 20 unidades y rompe `border_loop`, que exige grado 2 en cada
    // vertice de borde — el patron acababa sin planarizar.
    //
    // Se podan los bordes con un extremo LIBRE, repetidamente. Un contorno
    // cerrado sobrevive (todos sus vertices tienen grado 2); una firma suelta
    // se cae entera. Los pliegues NO se podan: un pliegue que muere en el aire
    // es un problema del patron, no ruido nuestro, y el editor ya lo dice.
    // MORIR SOBRE OTRO TRAZO ES UNA TERMINACION LEGITIMA. Un pliegue que cruza
    // el papel de lado a lado acaba justo en la linea del contorno, y en un PDF
    // los CRUCES NO SON VERTICES: no comparte vertice con nadie, luego la poda
    // por grado se lo comia. Medido en el `dragon_drop` de Lang: 65 trazos
    // podados, entre ellos casi todas sus montanas.
    //
    // El cruce tiene que caer en el INTERIOR del otro trazo, no en su punta.
    // Esa es la diferencia con una firma dibujada como polilinea: sus tramos se
    // tocan punta con punta, no se cruzan, asi que la poda sigue limpiandola.
    // Se mide UNA vez, contra el dibujo entero, antes de podar nada.
    let anclados: std::collections::HashSet<(i64, i64)> = {
        let tolerancia = escala * 2e-4;
        let mut set = std::collections::HashSet::new();
        for (i, (a, b, _, _)) in segments.iter().enumerate() {
            for p in [a, b] {
                let cruza = segments.iter().enumerate().any(|(j, (c, d, _, _))| {
                    if j == i {
                        return false;
                    }
                    let (q, dist) = proyectar(*p, *c, *d);
                    let lejos_de = |e: &(f64, f64)| {
                        ((q.0 - e.0).powi(2) + (q.1 - e.1).powi(2)).sqrt() > tolerancia
                    };
                    dist <= tolerancia && lejos_de(c) && lejos_de(d)
                });
                if cruza {
                    set.insert((quantize(p.0), quantize(p.1)));
                }
            }
        }
        set
    };
    let en_cruce = |p: &(f64, f64)| anclados.contains(&(quantize(p.0), quantize(p.1)));

    // Sin ningun monte y con valles, el negro es a la vez papel y monte: que un trazo negro acabe
    // en un valle es lo normal. Ahi sobra solo lo que no toca el patron.
    let hay = |segs: &[ColoredSeg], k: CreaseAssignment| segs.iter().any(|s| s.2 == k);
    let negro_es_monte =
        hay(&segments, CreaseAssignment::Valley) && !hay(&segments, CreaseAssignment::Mountain);

    let mut podados = 0usize;
    if negro_es_monte {
        let rectas: Vec<_> = segments.iter().map(|s| (s.0, s.1)).collect();
        let pieza = paper_edge::components(&rectas, escala * 2e-4);
        let con_valle: std::collections::HashSet<usize> = (segments.iter().zip(&pieza))
            .filter(|(s, _)| s.2 == CreaseAssignment::Valley)
            .map(|(_, p)| *p)
            .collect();
        let antes = segments.len();
        let mut pieza = pieza.iter();
        segments.retain(|_| pieza.next().is_some_and(|p| con_valle.contains(p)));
        podados = antes - segments.len();
    }
    let mut sigue = !negro_es_monte;
    while sigue {
        // Un contorno que no cierra por un pelo esta cerrado: se cuenta cuantos trazos de borde
        // acaban a menos de la tolerancia, no cuantos acaban en el mismo punto exacto.
        let mut grado: std::collections::HashMap<(i64, i64), usize> =
            std::collections::HashMap::new();
        {
            let cerca = escala * 2e-4;
            let puntas: Vec<(f64, f64)> = (segments.iter())
                .filter(|s| s.2 == CreaseAssignment::Border)
                .flat_map(|s| [s.0, s.1])
                .collect();
            let mut orden = puntas.clone();
            orden.sort_by(|p, q| p.0.total_cmp(&q.0));
            for p in &puntas {
                let desde = orden.partition_point(|q| q.0 < p.0 - cerca);
                let vecinas = (orden[desde..].iter())
                    .take_while(|q| q.0 <= p.0 + cerca)
                    .filter(|q| (q.0 - p.0).hypot(q.1 - p.1) <= cerca)
                    .count();
                grado.insert((quantize(p.0), quantize(p.1)), vecinas);
            }
        }
        let antes = segments.len();
        segments.retain(|(a, b, k, _)| {
            if !matches!(k, CreaseAssignment::Border) {
                return true;
            }
            let ga = grado.get(&(quantize(a.0), quantize(a.1))).copied().unwrap_or(0);
            let gb = grado.get(&(quantize(b.0), quantize(b.1))).copied().unwrap_or(0);
            (ga >= 2 || en_cruce(a)) && (gb >= 2 || en_cruce(b))
        });
        podados += antes - segments.len();
        sigue = segments.len() < antes;
    }
    if podados > 0 {
        notes.push(PdfNote::PrunedAnnotation { count: podados });
    }

    // EL PAPEL TIENE QUE CONTENER AL PATRON. Una figura negra CERRADA que no
    // envuelve los pliegues no es el contorno del papel: en el PDF real de Lang
    // es parte de su logotipo, y sobrevivia a la poda por tener todos sus
    // vertices con grado 2. `border_loop` la tomaba por papel, el patron entero
    // quedaba fuera y cada pliegue se rechazaba en silencio.
    {
        let caja = |pred: fn(&CreaseAssignment) -> bool, segs: &[ColoredSeg]| {
            let (mut minx, mut maxx, mut miny, mut maxy) =
                (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
            let mut hay = false;
            for (a, b, _, _) in segs.iter().filter(|(_, _, k, _)| pred(k)) {
                hay = true;
                for p in [a, b] {
                    minx = minx.min(p.0);
                    maxx = maxx.max(p.0);
                    miny = miny.min(p.1);
                    maxy = maxy.max(p.1);
                }
            }
            hay.then_some((minx, maxx, miny, maxy))
        };
        let pliegues =
            caja(|k| matches!(k, CreaseAssignment::Mountain | CreaseAssignment::Valley), &segments);
        let bordes = caja(|k| matches!(k, CreaseAssignment::Border), &segments);
        if let (Some(p), Some(b)) = (pliegues, bordes) {
            let margen = ((p.1 - p.0) + (p.3 - p.2)) * 1e-3;
            let contiene = b.0 <= p.0 + margen
                && b.1 >= p.1 - margen
                && b.2 <= p.2 + margen
                && b.3 >= p.3 - margen;
            if !contiene && !negro_es_monte {
                let n = segments
                    .iter()
                    .filter(|(_, _, k, _)| matches!(k, CreaseAssignment::Border))
                    .count();
                segments.retain(|(_, _, k, _)| !matches!(k, CreaseAssignment::Border));
                notes.push(PdfNote::BorderIgnored { count: n });
            }
        }
    }

    // CURADO DE MICROHUECOS. Medido sobre el PDF real de Lang: 536 extremos
    // quedan sueltos, pero su distancia MEDIANA al segmento mas cercano es
    // 0,0157 sobre un dibujo de 485 — un 0,0032 %. No son huecos del patron,
    // son imprecision de dibujo, invisible a ojo. Con una tolerancia de 0,02 %
    // se curan 501 de los 536.
    //
    // OJO con como se mide: la distancia al VERTICE mas cercano da una mediana
    // de 7,9 y sugiere que el patron esta roto. Es enganosa, porque en un PDF
    // los CRUCES no son vertices: un extremo que muere sobre otro trazo esta a
    // distancia cero de ese SEGMENTO y lejos de cualquier vertice.
    let mut curados = 0usize;
    let tolerancia = escala * 2e-4;
    // Las esquinas que el autor le puso al papel, antes de tocar nada.
    let esquinas: Vec<(f64, f64)> = (segments.iter())
        .filter(|s| s.2 == CreaseAssignment::Border)
        .flat_map(|s| [s.0, s.1])
        .collect();
    let clave = |p: &(f64, f64)| (quantize(p.0), quantize(p.1));
    let separacion =
        |p: &(f64, f64), q: &(f64, f64)| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();

    // FASE 1: LOS EXTREMOS, ENTRE SI. Dos extremos sueltos a un pelo uno del
    // otro son el mismo punto del patron dibujado dos veces, y se juntan ANTES
    // de proyectar sobre trazos.
    //
    // El orden no es un detalle. Medido en el `dragon_drop` de Lang: una recta a
    // 45° partida en dos tramos con 0,067 de salto: cada extremo se proyectaba
    // sobre la RECTA DEL OTRO —son paralelas— y acababan igual de separados que
    // al empezar, solo que cruzados. Proyectar contra una copia y mover los dos
    // a la vez no cura nada; hay que resolver el GRUPO y darle un solo destino.
    {
        let mut grado: std::collections::HashMap<(i64, i64), usize> =
            std::collections::HashMap::new();
        for (a, b, _, _) in segments.iter() {
            *grado.entry(clave(a)).or_default() += 1;
            *grado.entry(clave(b)).or_default() += 1;
        }
        let mut puntos: Vec<(f64, f64)> =
            segments.iter().flat_map(|(a, b, _, _)| [*a, *b]).collect();
        // Orden lexicografico: el destino de un grupo no puede depender de en que
        // orden venian los trazos en el fichero.
        puntos.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
        puntos.dedup_by(|p, q| clave(p) == clave(q));
        let suelto = |p: &(f64, f64)| grado.get(&clave(p)).copied().unwrap_or(0) == 1;

        let mut destino: std::collections::HashMap<(i64, i64), (f64, f64)> =
            std::collections::HashMap::new();
        for p in puntos.iter() {
            if !suelto(p) || destino.contains_key(&clave(p)) {
                continue;
            }
            let grupo: Vec<(f64, f64)> = puntos
                .iter()
                .copied()
                .filter(|q| clave(q) != clave(p) && separacion(p, q) <= tolerancia)
                .collect();
            if grupo.is_empty() {
                continue;
            }
            // Un vertice DE VERDAD (grado > 1) manda: el suelto se pega a el. Es
            // lo contrario de mover geometria que ya estaba bien conectada.
            let fijo = grupo
                .iter()
                .filter(|q| !suelto(q))
                .min_by(|x, y| separacion(p, x).total_cmp(&separacion(p, y)))
                .copied();
            let sueltos: Vec<(f64, f64)> =
                std::iter::once(*p).chain(grupo.iter().copied().filter(suelto)).collect();
            let objetivo = fijo.unwrap_or_else(|| {
                let n = sueltos.len() as f64;
                (
                    sueltos.iter().map(|q| q.0).sum::<f64>() / n,
                    sueltos.iter().map(|q| q.1).sum::<f64>() / n,
                )
            });
            for q in sueltos {
                destino.insert(clave(&q), objetivo);
            }
        }
        for (a, b, _, _) in segments.iter_mut() {
            for p in [&mut *a, &mut *b] {
                if let Some(q) = destino.get(&(quantize(p.0), quantize(p.1))) {
                    if clave(p) != clave(q) {
                        curados += 1;
                    }
                    *p = *q;
                }
            }
        }
    }

    // FASE 2: EL EXTREMO SOBRE EL TRAZO. Lo que queda suelto y muere en el
    // INTERIOR de otro trazo se proyecta sobre el. Los que mueren en una PUNTA
    // ya los cerro la fase 1, y volver a tratarlos aqui es justo el error que
    // cruzaba los pares.
    {
        let mut grado: std::collections::HashMap<(i64, i64), usize> =
            std::collections::HashMap::new();
        for (a, b, _, _) in segments.iter() {
            *grado.entry(clave(a)).or_default() += 1;
            *grado.entry(clave(b)).or_default() += 1;
        }
        let copia: Vec<ColoredSeg> = segments.clone();
        for (i, seg) in segments.iter_mut().enumerate() {
            for extremo in 0..2 {
                let p = if extremo == 0 { seg.0 } else { seg.1 };
                if grado.get(&clave(&p)).copied().unwrap_or(0) != 1 {
                    continue; // ya conecta con algo
                }
                let mut mejor: Option<((f64, f64), f64)> = None;
                for (j, (a, b, _, _)) in copia.iter().enumerate() {
                    if j == i {
                        continue;
                    }
                    let (q, d) = proyectar(p, *a, *b);
                    let interior = separacion(&q, a) > tolerancia && separacion(&q, b) > tolerancia;
                    if d <= tolerancia && interior && mejor.is_none_or(|(_, md)| d < md) {
                        mejor = Some((q, d));
                    }
                }
                if let Some((q, _)) = mejor {
                    if extremo == 0 {
                        seg.0 = q;
                    } else {
                        seg.1 = q;
                    }
                    curados += 1;
                }
            }
        }
    }
    if curados > 0 {
        notes.push(PdfNote::HealedGaps { count: curados });
    }

    // FASE 3: EL RABILLO. Un trazo dibujado mas largo de lo debido atraviesa un
    // vertice y ASOMA por el otro lado. Lo que asoma no toca nada, y `planar` lo
    // rechaza con razon: un pliegue que muere en papel virgen no pliega.
    //
    // El criterio NO es que la punta este cerca del vertice —en el `dragon_drop`
    // de Lang el rabillo mide 0,526, siete veces la tolerancia— sino que el TRAZO
    // PASE por el vertice, a 0,0075 de su recta, y que lo que asome sea un
    // RABILLO. El tope del 20 % del largo es lo que separa un rabillo de dibujo
    // de medio pliegue: borrar geometria hasta que «pliegue» seria falsear el
    // patron, asi que media linea suelta se queda suelta y el editor la arregla.
    let mut recortados = 0usize;
    let mut rabillo_mayor = 0.0f64;
    {
        let mut grado: std::collections::HashMap<(i64, i64), usize> =
            std::collections::HashMap::new();
        for (a, b, _, _) in segments.iter() {
            *grado.entry(clave(a)).or_default() += 1;
            *grado.entry(clave(b)).or_default() += 1;
        }
        let nudos: Vec<(f64, f64)> = {
            let mut v: Vec<(f64, f64)> = segments
                .iter()
                .flat_map(|(a, b, _, _)| [*a, *b])
                .filter(|p| grado.get(&clave(p)).copied().unwrap_or(0) >= 2)
                .collect();
            v.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
            v.dedup_by(|p, q| clave(p) == clave(q));
            v
        };
        for seg in segments.iter_mut() {
            for extremo in 0..2 {
                let (p, otro) = if extremo == 0 { (seg.0, seg.1) } else { (seg.1, seg.0) };
                if grado.get(&clave(&p)).copied().unwrap_or(0) != 1 {
                    continue;
                }
                let largo = separacion(&p, &otro);
                let mut mejor: Option<((f64, f64), f64)> = None;
                for nudo in nudos.iter() {
                    let (q, d) = proyectar(*nudo, p, otro);
                    let rabillo = separacion(&p, &q);
                    // Fuera de la recta, ya pegado, mas alla del otro extremo, o
                    // demasiado grande para ser un rabillo.
                    if d > tolerancia
                        || rabillo <= tolerancia
                        || rabillo > largo * 0.2
                        || separacion(&q, &otro) <= tolerancia
                    {
                        continue;
                    }
                    if mejor.is_none_or(|(_, r)| rabillo < r) {
                        mejor = Some((*nudo, rabillo));
                    }
                }
                if let Some((nudo, rabillo)) = mejor {
                    if extremo == 0 {
                        seg.0 = nudo;
                    } else {
                        seg.1 = nudo;
                    }
                    recortados += 1;
                    rabillo_mayor = rabillo_mayor.max(rabillo);
                }
            }
        }
    }
    if recortados > 0 {
        notes.push(PdfNote::TrimmedOvershoot { count: recortados, longest: rabillo_mayor });
    }

    // FASE 3b: LA PUNTA QUE NO LLEGA AL BORDE. Hay quien acaba los pliegues justo antes del papel,
    // para que se vean mejor. Se alargan en su direccion si lo primero que encuentran es el borde.
    let alargadas = alargar_hasta_el_borde(&mut segments, escala, tolerancia);
    if alargadas > 0 {
        notes.push(PdfNote::ReachedEdge { count: alargadas });
    }

    // SOLDADURA DE ENCUENTROS. Curar el hueco mueve el extremo encima del trazo
    // vecino, pero el ANFITRION sigue de una pieza: el extremo queda apoyado en
    // una linea que nadie ha partido y `planar` lo rechaza por colgante. Su
    // tolerancia es `RELATIVE_EPSILON`, 1e-12 RELATIVO, y el ruido de un dibujo
    // real esta cinco ordenes de magnitud por encima — medido en el
    // `dragon_drop` de Lang: 17 extremos sueltos, 16 a menos del 0,02 %. De ahi
    // que el corte se haga AQUI, que es donde se conoce la escala del dibujo.
    //
    // Se parte por el extremo EXACTO, no por su proyeccion, igual que hace
    // `planar::pair_split_points` con los T-junction y por la misma razon:
    // reutilizar el punto que ya existe no deja deriva entre las dos mitades.
    //
    // Solo sueldan los extremos LIBRES. Uno que ya conecta con algo no esta
    // colgando, y partir por el seria reinterpretar un dibujo que se entiende.
    let mut soldados = 0usize;
    {
        let mut grado: std::collections::HashMap<(i64, i64), usize> =
            std::collections::HashMap::new();
        for (a, b, _, _) in segments.iter() {
            *grado.entry((quantize(a.0), quantize(a.1))).or_default() += 1;
            *grado.entry((quantize(b.0), quantize(b.1))).or_default() += 1;
        }
        let libres: Vec<(f64, f64)> = segments
            .iter()
            .flat_map(|(a, b, _, _)| [*a, *b])
            .filter(|p| grado.get(&(quantize(p.0), quantize(p.1))).copied().unwrap_or(0) == 1)
            .collect();
        let mut partidos: Vec<ColoredSeg> = Vec::with_capacity(segments.len());
        for (a, b, k, h) in segments.iter() {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l2 = dx * dx + dy * dy;
            let mut cortes: Vec<(f64, (f64, f64))> = Vec::new();
            for p in libres.iter() {
                let (q, d) = proyectar(*p, *a, *b);
                let lejos_de = |e: &(f64, f64)| {
                    ((q.0 - e.0).powi(2) + (q.1 - e.1).powi(2)).sqrt() > tolerancia
                };
                // Fuera del alcance, o cayendo en una PUNTA del anfitrion: en la
                // punta no hay nada que partir, y ese caso lo cierra el curado
                // pegando los dos extremos.
                if d > tolerancia || !lejos_de(a) || !lejos_de(b) || l2 <= 0.0 {
                    continue;
                }
                cortes.push((((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2, *p));
            }
            if cortes.is_empty() {
                partidos.push((*a, *b, *k, *h));
                continue;
            }
            cortes.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut cadena = vec![*a];
            for (_, p) in cortes {
                let ultimo = *cadena.last().expect("la cadena arranca con un punto");
                if quantize(p.0) == quantize(ultimo.0) && quantize(p.1) == quantize(ultimo.1) {
                    continue; // dos extremos libres en el mismo sitio: un solo corte
                }
                cadena.push(p);
            }
            cadena.push(*b);
            soldados += cadena.len() - 2;
            for tramo in cadena.windows(2) {
                partidos.push((tramo[0], tramo[1], *k, *h));
            }
        }
        segments = partidos;
    }
    if soldados > 0 {
        notes.push(PdfNote::WeldedTJunction { count: soldados });
    }

    // FASE 4: LOS VERTICES, ENTRE SI Y CONTRA LOS TRAZOS. Todo lo anterior cura
    // extremos SUELTOS (grado 1). Pero un vertice de grado >= 2 tambien puede
    // quedar a un pelo de otro vertice, o de un trazo al que no toca, y entonces
    // no hay extremo que curar: son dos rasgos que el autor dibujo como UNO.
    // `planarize` los acaba separando en microtramos (en el `dragon_drop` de Lang
    // son 137 pliegues de menos de 0,01) y cada uno deja un vertice de grado 2 en
    // angulo, que no tiene recta alrededor de la que girar: bloquea el plegado.
    let (fusionados, mayor_fusion, partidos_cerca, mayor_partido) =
        curar_vertices_cercanos(&mut segments, escala * TOLERANCIA_VERTICES, paso);
    if fusionados > 0 {
        notes.push(PdfNote::MergedNearbyVertices { count: fusionados, longest: mayor_fusion });
    }
    if partidos_cerca > 0 {
        notes.push(PdfNote::SplitAtNearbyVertex { count: partidos_cerca, longest: mayor_partido });
    }

    // EL PAPEL QUE NO ESTA, o que esta a medias. Si el borde dibujado no es una vuelta cerrada (o
    // el negro hace tambien de monte), el papel es la silueta del dibujo; ver `paper_edge`.
    if negro_es_monte || !borde_cerrado(&segments, &clave) {
        let rectas: Vec<_> = segments.iter().map(|s| (s.0, s.1)).collect();
        // Donde el borde y un pliegue van uno encima del otro, manda el borde.
        let de_borde = |i: usize| segments[i].2 == CreaseAssignment::Border;
        if let Some(s) = paper_edge::silhouette(&rectas, tolerancia, de_borde) {
            let dibujado = s.drawn_by.iter().all(|&i| de_borde(i));
            let mut nuevos: Vec<ColoredSeg> = (segments.iter().zip(&s.inside))
                .flat_map(|(seg, dentro)| dentro.iter().map(|&(a, b)| (a, b, seg.2, seg.3)))
                .collect();
            let negros = nuevos.iter().filter(|n| n.2 == CreaseAssignment::Border).count();
            if negro_es_monte && negros > 0 {
                for n in nuevos.iter_mut().filter(|n| n.2 == CreaseAssignment::Border) {
                    n.2 = CreaseAssignment::Mountain;
                }
                notes.push(PdfNote::SolidBlackAsMountain { count: negros });
            }
            let n = s.corners.len();
            nuevos.extend((0..n).map(|i| {
                (s.corners[i], s.corners[(i + 1) % n], CreaseAssignment::Border, Hue::Black)
            }));
            segments = nuevos;
            if !dibujado {
                notes.push(PdfNote::PaperFromSilhouette);
            }
        }
    }
    enderezar_borde(&mut segments, &esquinas, escala * TOLERANCIA_VERTICES, &clave);
    if borde_cerrado(&segments, &clave) {
        let cortados = recortar_al_borde(&mut segments, escala);
        if cortados > 0 {
            notes.push(PdfNote::TrimmedAtEdge { count: cortados });
        }
    }

    // EL NEGRO CONTINUO DE DENTRO ES UNA MONTANA. Cuando el fichero usa el
    // convenio del guion (hay valles) pero no sale ni una montana, es que sus
    // montanas van en negro continuo — como el `dragon_drop` de Lang, que
    // entraba con 0 montanas y 170 «bordes». Un contorno de papel son CUATRO
    // lados: 170 no es un contorno.
    //
    // Se reclasifica lo que NO toca el borde de la caja. Lo que esta en el
    // perimetro sigue siendo borde, que es lo que un contorno es por
    // definicion: la frontera del patron.
    if !segments.iter().any(|(_, _, k, _)| matches!(k, CreaseAssignment::Mountain))
        && segments.iter().any(|(_, _, k, _)| matches!(k, CreaseAssignment::Valley))
    {
        let (mut minx, mut maxx, mut miny, mut maxy) =
            (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for (a, b, _, _) in segments.iter() {
            for p in [a, b] {
                minx = minx.min(p.0);
                maxx = maxx.max(p.0);
                miny = miny.min(p.1);
                maxy = maxy.max(p.1);
            }
        }
        let margen = ((maxx - minx) + (maxy - miny)) * 1e-4;
        // Un trazo es contorno si YACE SOBRE una de las cuatro rectas del
        // borde, no si las toca. La diferencia importa: un pliegue que cruza el
        // papel de lado a lado toca el borde en sus DOS extremos y no por eso
        // es un contorno.
        let sobre_el_borde = |a: &(f64, f64), b: &(f64, f64)| {
            let pegado =
                |u: f64, v: f64, r: f64| (u - r).abs() <= margen && (v - r).abs() <= margen;
            pegado(a.0, b.0, minx)
                || pegado(a.0, b.0, maxx)
                || pegado(a.1, b.1, miny)
                || pegado(a.1, b.1, maxy)
        };
        let mut reclasificados = 0usize;
        for (a, b, k, _) in segments.iter_mut() {
            if matches!(k, CreaseAssignment::Border) && !sobre_el_borde(a, b) {
                *k = CreaseAssignment::Mountain;
                reclasificados += 1;
            }
        }
        if reclasificados > 0 {
            notes.push(PdfNote::SolidBlackAsMountain { count: reclasificados });
        } else {
            notes.push(PdfNote::DashConvention);
        }
    }

    // PEGADO AL BORDE. El papel se derivara de la caja envolvente, y un extremo
    // que se queda a milesimas de ella no termina en el borde: queda COLGANDO y
    // el patron no planariza. Es precision de dibujo, no un defecto del patron,
    // asi que se pega al borde lo que esta a menos de un paso de rejilla.
    {
        let (mut minx, mut maxx, mut miny, mut maxy) =
            (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for (a, b, _, _) in segments.iter() {
            for p in [a, b] {
                minx = minx.min(p.0);
                maxx = maxx.max(p.0);
                miny = miny.min(p.1);
                maxy = maxy.max(p.1);
            }
        }
        // La MISMA tolerancia que el curado (0,02 % del tamano): el borde no es
        // un segmento sobre el que proyectar —un patron puede no dibujar su
        // contorno, como el PDF real de Lang— asi que si aqui se usara una
        // tolerancia mas fina, los extremos que mueren en el borde seguirian
        // colgando mientras los de dentro ya estarian curados.
        // Con un papel dibujado que no es un rectangulo no hay caja que valga: el borde es el suyo.
        let en_la_caja = |p: &(f64, f64)| {
            (p.0 - minx).min(maxx - p.0).min(p.1 - miny).min(maxy - p.1) <= tolerancia
        };
        let otro_papel = borde_cerrado(&segments, &clave)
            && !(segments.iter().filter(|s| s.2 == CreaseAssignment::Border)).all(|s| {
                let medio = ((s.0 .0 + s.1 .0) / 2.0, (s.0 .1 + s.1 .1) / 2.0);
                en_la_caja(&s.0) && en_la_caja(&s.1) && en_la_caja(&medio)
            });
        let pegar = |v: &mut f64, lo: f64, hi: f64| {
            if otro_papel {
                return;
            }
            if (*v - lo).abs() <= tolerancia {
                *v = lo;
            } else if (*v - hi).abs() <= tolerancia {
                *v = hi;
            }
        };
        for (a, b, _, _) in segments.iter_mut() {
            pegar(&mut a.0, minx, maxx);
            pegar(&mut b.0, minx, maxx);
            pegar(&mut a.1, miny, maxy);
            pegar(&mut b.1, miny, maxy);
        }
    }

    // El eje `y` NO se invierte: el origen del PDF ya esta abajo a la izquierda,
    // igual que el del documento (por eso `crate::pdf` es el unico export que no
    // emite un volteo).
    let mut index: std::collections::HashMap<(i64, i64), usize> = std::collections::HashMap::new();
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut creases: Vec<Crease> = Vec::new();
    // La clase de color de cada pliegue, en paralelo a `creases`: de ella salen los roles.
    let mut hues: Vec<Hue> = Vec::new();
    for (a, b, assignment, hue) in segments {
        if quantize(a.0) == quantize(b.0) && quantize(a.1) == quantize(b.1) {
            continue; // segmento degenerado
        }
        let mut id_of = |p: (f64, f64)| {
            *index.entry((quantize(p.0), quantize(p.1))).or_insert_with(|| {
                vertices
                    .push(Vertex { position: nalgebra::Point2::new(p.0, p.1), is_boundary: false });
                vertices.len() - 1
            })
        };
        let (v0, v1) = (id_of(a), id_of(b));
        creases.push(Crease { v0, v1, assignment, target_fold_angle: 0.0 });
        hues.push(hue);
    }

    let mut cp = CreasePattern { vertices, creases, faces: Vec::new() };

    // LAS AUXILIARES QUE PARTEN DE UN VERTICE BLOQUEANTE. Una linea gris no es un
    // pliegue y no se convierte en uno. Pero medido en el `dragon_drop` de Lang,
    // los dos vertices que aun bloquean tras el curado son de grado 3 sin par
    // colineal y de cada uno parte una de esas lineas grises: el autor dejo ahi
    // una referencia, y quiza un pliegue sin dibujar. Se SENALA donde, que es lo
    // que le sirve al usuario para decidir.
    //
    // El criterio de bloqueo es el del motor (`rigid_blocking_vertices`), no una
    // copia: si cambia alli, cambia aqui. Solo cuentan los vertices que no tocan
    // el contorno, porque los del borde no son interiores.
    if !auxiliares_segs.is_empty() {
        let bloqueantes: Vec<(f64, f64)> = engine::bar_hinge::rigid_blocking_vertices(&cp)
            .into_iter()
            .filter(|&v| {
                !cp.creases.iter().any(|c| {
                    (c.v0 == v || c.v1 == v) && matches!(c.assignment, CreaseAssignment::Border)
                })
            })
            .map(|v| (cp.vertices[v].position.x, cp.vertices[v].position.y))
            .collect();
        let alcance = escala * TOLERANCIA_VERTICES;
        let mut posiciones: Vec<(f64, f64)> = Vec::new();
        for b in bloqueantes.iter() {
            let toca = auxiliares_segs.iter().any(|(p, q)| {
                [p, q].iter().any(|e| ((e.0 - b.0).powi(2) + (e.1 - b.1).powi(2)).sqrt() <= alcance)
            });
            if toca {
                posiciones.push(*b);
            }
        }
        if !posiciones.is_empty() {
            notes.push(PdfNote::AuxiliaryAtBlockingVertex { positions: posiciones });
        }
    }

    let no_es_monte_valle = assignment_not_mountain_valley(&cp);
    if let Some((degree_four, maekawa_ok)) = no_es_monte_valle {
        notes.push(PdfNote::AssignmentNotMountainValley { degree_four, maekawa_ok });
    }

    // LOS ROLES. La nota de arriba (la asignacion leida no es monte/valle) y la paleta de
    // colores deciden la convencion: sin ella, un fichero estructural sale `Free` y uno monte/
    // valle de verdad, `MvReal`. Clasificar nunca toca la asignacion ni la geometria.
    let convencion = conventions::detect(no_es_monte_valle.is_some(), hues.iter().copied());
    let mut roles: Vec<CreaseRole> = cp
        .creases
        .iter()
        .zip(&hues)
        .map(|(c, hue)| {
            if c.assignment == CreaseAssignment::Border {
                return CreaseRole::Border;
            }
            match (convencion, hue) {
                (Some(Convention::Lang), Hue::Green) => CreaseRole::Contour { parity: 0 },
                (Some(Convention::Lang), Hue::Brown) => CreaseRole::Contour { parity: 1 },
                (Some(Convention::Lang), Hue::Red) => CreaseRole::Ridge,
                (Some(Convention::Lang), Hue::Blue) => CreaseRole::Hinge,
                _ if no_es_monte_valle.is_some() => CreaseRole::Free,
                _ => CreaseRole::MvReal,
            }
        })
        .collect();

    // EL GRIS ES REFERENCIA. Antes se tiraba; ahora entra como pliegue `Flat` (no pliega) con su
    // geometria EXACTA, DESPUES de todo lo demas: no entra en el curado (no mueve nada del
    // patron) y los vertices del patron conservan su indice. Los extremos que caen en un vertice
    // del patron lo comparten.
    let mut referencias = 0usize;
    {
        let mut vistos: std::collections::HashSet<((i64, i64), (i64, i64))> =
            std::collections::HashSet::new();
        for (a, b) in auxiliares_segs.iter() {
            let (mut p, mut q) = ((quantize(a.0), quantize(a.1)), (quantize(b.0), quantize(b.1)));
            if p == q {
                continue; // degenerado
            }
            if q < p {
                std::mem::swap(&mut p, &mut q);
            }
            if !vistos.insert((p, q)) {
                continue; // el mismo trazo dibujado dos veces
            }
            let mut id_of = |p: (f64, f64)| {
                *index.entry((quantize(p.0), quantize(p.1))).or_insert_with(|| {
                    cp.vertices.push(Vertex {
                        position: nalgebra::Point2::new(p.0, p.1),
                        is_boundary: false,
                    });
                    cp.vertices.len() - 1
                })
            };
            let (v0, v1) = (id_of(*a), id_of(*b));
            cp.creases.push(Crease {
                v0,
                v1,
                assignment: CreaseAssignment::Flat,
                target_fold_angle: 0.0,
            });
            roles.push(CreaseRole::Reference);
            referencias += 1;
        }
    }
    if referencias > 0 {
        notes.push(PdfNote::AuxiliaryAsReference { count: referencias });
    }

    Ok(PdfOutcome { cp, roles, notes })
}

/// Lo mas lejos del borde, relativo al dibujo, que puede quedarse la punta de un pliegue.
const CORTA: f64 = 0.015;

/// La casilla de un punto: dos puntos en la misma son el mismo.
type Clave<'a> = &'a dyn Fn(&(f64, f64)) -> (i64, i64);

/// Alarga las puntas sueltas de pliegue que se quedan a un paso del borde, y dice cuantas.
fn alargar_hasta_el_borde(segments: &mut [ColoredSeg], escala: f64, tolerancia: f64) -> usize {
    let copia = segments.to_vec();
    let mut alargadas = 0;
    for (i, seg) in segments.iter_mut().enumerate() {
        if seg.2 == CreaseAssignment::Border {
            continue;
        }
        for final_ in [false, true] {
            let (p, otro) = if final_ { (seg.1, seg.0) } else { (seg.0, seg.1) };
            let largo = (p.0 - otro.0).hypot(p.1 - otro.1);
            let hacia = ((p.0 - otro.0) / largo, (p.1 - otro.1) / largo);
            let otros = || copia.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, s)| s);
            if otros().any(|s| curves::from_segment(p, s.0, s.1).0 <= tolerancia) {
                continue; // no esta suelta
            }
            let primero = otros()
                .filter_map(|s| Some((dashes::ray(p, hacia, s.0, s.1)?, s.2)))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((d, CreaseAssignment::Border)) = primero {
                if d <= CORTA * escala {
                    let q = (p.0 + d * hacia.0, p.1 + d * hacia.1);
                    *if final_ { &mut seg.1 } else { &mut seg.0 } = q;
                    alargadas += 1;
                }
            }
        }
    }
    alargadas
}

/// Un pliegue que muere en el borde lo parte por SU punta, que cae a un pelo del lado: el lado
/// queda doblado y el papel gana esquinas que el autor no le puso. Aqui vuelven al lado recto.
fn enderezar_borde(
    segments: &mut Vec<ColoredSeg>,
    esquinas: &[(f64, f64)],
    tau: f64,
    clave: Clave,
) {
    if esquinas.is_empty() || !borde_cerrado(segments, clave) {
        return;
    }
    let mut vecinos: std::collections::BTreeMap<(i64, i64), Vec<(f64, f64)>> = Default::default();
    for (a, b, ..) in segments.iter().filter(|s| s.2 == CreaseAssignment::Border) {
        vecinos.entry(clave(a)).or_default().push(*b);
        vecinos.entry(clave(b)).or_default().push(*a);
    }
    let puesta = |p: &(f64, f64)| esquinas.iter().any(|q| (p.0 - q.0).hypot(p.1 - q.1) <= tau);
    let mut destino: std::collections::HashMap<(i64, i64), (f64, f64)> = Default::default();
    for (ahora, v) in &vecinos {
        let p = vecinos[&clave(&v[0])].iter().find(|q| clave(q) == *ahora).copied();
        let Some(p) = p else { continue };
        // La esquina que se fundio con un pliegue vecino vuelve a su sitio.
        let lejos = |q: &(f64, f64)| (p.0 - q.0).hypot(p.1 - q.1);
        let suya = esquinas.iter().min_by(|a, b| lejos(a).total_cmp(&lejos(b)));
        if let Some(q) = suya.filter(|q| lejos(q) <= tau) {
            destino.insert(*ahora, *q);
            continue;
        }
        // Hacia cada lado, hasta la primera esquina del autor.
        let hasta = |mut q: (f64, f64)| {
            let mut antes = *ahora;
            while !puesta(&q) && clave(&q) != *ahora {
                let sigue = vecinos[&clave(&q)].iter().find(|r| clave(r) != antes).copied();
                antes = clave(&q);
                q = sigue.unwrap_or(p);
            }
            q
        };
        let (recto, d) = proyectar(p, hasta(v[0]), hasta(v[1]));
        if d <= 2.0 * tau {
            destino.insert(*ahora, recto);
        }
    }
    for (a, b, ..) in segments.iter_mut() {
        for p in [a, b] {
            if let Some(q) = destino.get(&clave(p)) {
                *p = *q;
            }
        }
    }
    segments.retain(|s| clave(&s.0) != clave(&s.1));
}

/// Corta en el borde los pliegues que se pasan del papel como mucho `CORTA`, y dice cuantos. Los
/// que se pasan un pelo solo se apoyan en el.
fn recortar_al_borde(segments: &mut Vec<ColoredSeg>, escala: f64) -> usize {
    type Punto = (f64, f64);
    let borde: Vec<(Punto, Punto)> =
        (segments.iter()).filter(|s| s.2 == CreaseAssignment::Border).map(|s| (s.0, s.1)).collect();
    let apoyo = |p: Punto| {
        (borde.iter().map(|l| proyectar(p, l.0, l.1)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((p, 0.0))
    };
    let dentro = |p: Punto| {
        let corta = |l: &&(Punto, Punto)| {
            let (a, b) = **l;
            (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) * (b.0 - a.0) / (b.1 - a.1)
        };
        borde.iter().filter(corta).count() % 2 == 1
    };
    let pelo = escala * TOLERANCIA_VERTICES;
    // Lo que se sale cada punta; lo que esta a un pelo por fuera se apoya ya en el borde.
    let asentar = |p: &mut Punto| {
        if dentro(*p) {
            return 0.0;
        }
        let (q, d) = apoyo(*p);
        if d <= pelo {
            *p = q;
            return 0.0;
        }
        d
    };
    let mut cortados = 0;
    segments.retain_mut(|(a, b, k, _)| {
        if *k == CreaseAssignment::Border {
            return true;
        }
        let (fuera_a, fuera_b) = (asentar(a), asentar(b));
        if fuera_a.max(fuera_b) == 0.0 {
            // Tumbado sobre el borde no pliega nada.
            let medio = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            return a != b && [*a, medio, *b].iter().any(|p| apoyo(*p).1 > 1e-5 * escala);
        }
        if fuera_a.max(fuera_b) > CORTA * escala {
            return true; // eso no es pasarse un poco: que lo diga el motor
        }
        let (queda, sale) = if fuera_a > 0.0 { (*b, a) } else { (*a, b) };
        if fuera_a.min(fuera_b) > 0.0 {
            return false;
        }
        cortados += 1;
        let largo = (sale.0 - queda.0).hypot(sale.1 - queda.1);
        let hacia = ((sale.0 - queda.0) / largo, (sale.1 - queda.1) / largo);
        let choque = (borde.iter().filter_map(|l| dashes::ray(queda, hacia, l.0, l.1)))
            .min_by(f64::total_cmp);
        match choque {
            Some(d) if d > pelo && dentro(queda) => {
                *sale = apoyo((queda.0 + d * hacia.0, queda.1 + d * hacia.1)).0;
                true
            }
            _ => false,
        }
    });
    cortados
}

/// ¿El borde dibujado es una sola vuelta?
fn borde_cerrado(segments: &[ColoredSeg], clave: Clave) -> bool {
    let mut vecinos: std::collections::HashMap<(i64, i64), Vec<(i64, i64)>> = Default::default();
    for (a, b, ..) in segments.iter().filter(|s| s.2 == CreaseAssignment::Border) {
        vecinos.entry(clave(a)).or_default().push(clave(b));
        vecinos.entry(clave(b)).or_default().push(clave(a));
    }
    let Some(&inicio) = vecinos.keys().min() else { return false };
    if vecinos.values().any(|v| v.len() != 2) {
        return false;
    }
    let (mut antes, mut ahora, mut pasos) = (inicio, vecinos[&inicio][0], 1);
    while ahora != inicio {
        let v = &vecinos[&ahora];
        let sigue = if v[0] == antes { v[1] } else { v[0] };
        (antes, ahora) = (ahora, sigue);
        pasos += 1;
    }
    pasos == vecinos.len()
}

/// `Some((vertices interiores de grado 4, cuantos cumplen Maekawa))` si la asignacion de `cp`
/// NO parece monte/valle (al menos [`MIN_GRADO_CUATRO`] de esos vertices y menos del 25 % cumple
/// 3-1): el criterio del aviso [`PdfNote::AssignmentNotMountainValley`]. El editor lo usa sobre
/// el patron abierto para ofrecer el calculo de montes y valles con la asignacion actual
/// ignorada.
pub fn assignment_not_mountain_valley(cp: &CreasePattern) -> Option<(usize, usize)> {
    let (degree_four, maekawa_ok) = maekawa_de_grado_cuatro(cp)?;
    (degree_four >= MIN_GRADO_CUATRO && maekawa_ok * 4 < degree_four)
        .then_some((degree_four, maekawa_ok))
}

/// Cuantos vertices interiores de grado 4 hacen falta para opinar sobre la
/// asignacion: con menos, un patron pequeno con un par de errores del autor
/// daria una alarma que no merece.
const MIN_GRADO_CUATRO: usize = 8;

/// `(vertices interiores de grado 4, cuantos cumplen Maekawa)` del patron ya
/// PARTIDO en sus cruces —en un PDF los cruces no son vertices, y son justo
/// los vertices que delatan una coloracion que no es monte/valle—. Se parte
/// con el mismo `planar` que usara el editor, sobre la caja del dibujo. Si no
/// planariza, no se opina (`None`): de eso ya avisa el editor.
///
/// Por que grado 4 y no todos: es el vertice mas comun de un patron real y el
/// unico donde la regla es tajante (3-1). Medido en el `dragon_drop` de Lang:
/// 0 de 196 con la lectura actual, y 0 con CUALQUIER lectura de sus colores.
fn maekawa_de_grado_cuatro(cp: &CreasePattern) -> Option<(usize, usize)> {
    use engine::planar::{Segment, SegmentAssignment};
    let (mut minx, mut maxx, mut miny, mut maxy) =
        (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for v in &cp.vertices {
        minx = minx.min(v.position.x);
        maxx = maxx.max(v.position.x);
        miny = miny.min(v.position.y);
        maxy = maxy.max(v.position.y);
    }
    let segmentos: Vec<Segment> = cp
        .creases
        .iter()
        .filter_map(|c| {
            let assignment = match c.assignment {
                CreaseAssignment::Mountain => SegmentAssignment::Mountain,
                CreaseAssignment::Valley => SegmentAssignment::Valley,
                _ => return None,
            };
            let (p, q) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
            Some(Segment { p1: (p.x, p.y), p2: (q.x, q.y), assignment })
        })
        .collect();
    if segmentos.is_empty() || !(maxx > minx && maxy > miny) {
        return None;
    }
    let caja = [(minx, miny), (maxx, miny), (maxx, maxy), (minx, maxy)];
    let plano = engine::planar::planarize_with_border(&caja, &segmentos).ok()?;
    let n = plano.vertices.len();
    let (mut m, mut v, mut borde) = (vec![0usize; n], vec![0usize; n], vec![false; n]);
    for c in &plano.creases {
        for x in [c.v0, c.v1] {
            match c.assignment {
                CreaseAssignment::Mountain => m[x] += 1,
                CreaseAssignment::Valley => v[x] += 1,
                _ => borde[x] = true,
            }
        }
    }
    let mut grado_cuatro = 0;
    let mut cumplen = 0;
    for x in 0..n {
        if borde[x] || plano.vertices[x].is_boundary || m[x] + v[x] != 4 {
            continue;
        }
        grado_cuatro += 1;
        if m[x].abs_diff(v[x]) == 2 {
            cumplen += 1;
        }
    }
    Some((grado_cuatro, cumplen))
}

/// Tolerancia RELATIVA (al lado mayor del dibujo) con la que se unen vertices
/// cercanos: 5e-4.
///
/// MEDIDA en el `dragon_drop` de Lang (escala 371, paso de rejilla 16,97), sobre
/// el dibujo ya curado de extremos y ANTES de unir nada. Las distancias de un
/// vertice de grado >= 2 a lo mas cercano que no toca son:
///
/// - vertice a vertice: 0,016 (cuatro pares), y despues 0,485, 0,526 y 0,88;
/// - vertice a interior de trazo: una nube continua de 0,001 a 0,065 (unas 120
///   medidas) y despues un SALTO limpio hasta 0,338, 0,348, 0,485, 0,526 y 0,79.
///
/// Hay dos poblaciones: el ruido de dibujo llega hasta 0,065 y lo siguiente que
/// existe esta a 0,338, cinco veces mas lejos. 5e-4 son 0,185: 2,8 veces el
/// ruido mayor y 1,8 por debajo del primer rasgo que no lo es, en mitad del
/// hueco. Es el 1,1 % del paso de rejilla (16,97), asi que no funde lineas de
/// rejilla vecinas.
///
/// Barrido del resultado completo (planarizado) en bloqueantes: con 2e-4
/// (0,074), 5e-4 y 1e-3 salen 6, los tres iguales — 0,074 ya cubre todo el
/// ruido. Subir a 1,6e-3 (0,6) da 4 y a 3,5e-3 (1,3) da 2, pero lo que se
/// consigue es fundir 0,485-0,88 de distancia, que ya es rasgo y no ruido; y 1,3
/// es el 7,7 % del paso de rejilla. Esos bloqueantes se quedan para el usuario.
const TOLERANCIA_VERTICES: f64 = 5e-4;

/// Funde vertices de grado >= 2 que estan a <= `tau` uno de otro y parte los
/// trazos sobre cuyo interior cae un vertice a <= `tau` sin tocarlo.
///
/// Devuelve `(fusionados, mayor desplazamiento al fundir, partidos, mayor
/// desplazamiento al partir)`.
fn curar_vertices_cercanos(
    segments: &mut Vec<ColoredSeg>,
    tau: f64,
    paso: f64,
) -> (usize, f64, usize, f64) {
    let clave = |p: &(f64, f64)| ((p.0 / paso).round() as i64, (p.1 / paso).round() as i64);
    let dist = |p: &(f64, f64), q: &(f64, f64)| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
    let grados = |segs: &[ColoredSeg]| {
        let mut g: std::collections::HashMap<(i64, i64), usize> = std::collections::HashMap::new();
        for (a, b, _, _) in segs {
            *g.entry(clave(a)).or_default() += 1;
            *g.entry(clave(b)).or_default() += 1;
        }
        g
    };

    // FUSION. El representante de un grupo es el vertice de MAYOR grado (el que
    // ya esta bien conectado es el que menos se mueve) y, a igualdad, el primero
    // en orden lexicografico: el resultado no puede depender del orden de los
    // trazos en el fichero. Se agrupa contra el REPRESENTANTE, no en cadena: una
    // fila de vertices a tau de su vecino no puede arrastrarse entera.
    let mut fusionados = 0usize;
    let mut mayor_fusion = 0.0f64;
    {
        let grado = grados(segments);
        let mut puntos: Vec<(f64, f64)> =
            segments.iter().flat_map(|(a, b, _, _)| [*a, *b]).collect();
        puntos.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
        puntos.dedup_by(|p, q| clave(p) == clave(q));
        let g = |p: &(f64, f64)| grado.get(&clave(p)).copied().unwrap_or(0);
        let mut nudos: Vec<(f64, f64)> = puntos.into_iter().filter(|p| g(p) >= 2).collect();
        nudos.sort_by(|p, q| g(q).cmp(&g(p)).then(p.0.total_cmp(&q.0)).then(p.1.total_cmp(&q.1)));
        let mut destino: std::collections::HashMap<(i64, i64), (f64, f64)> =
            std::collections::HashMap::new();
        let mut absorbido = vec![false; nudos.len()];
        for i in 0..nudos.len() {
            if absorbido[i] {
                continue;
            }
            for j in (i + 1)..nudos.len() {
                if !absorbido[j] && dist(&nudos[i], &nudos[j]) <= tau {
                    absorbido[j] = true;
                    destino.insert(clave(&nudos[j]), nudos[i]);
                    fusionados += 1;
                    mayor_fusion = mayor_fusion.max(dist(&nudos[i], &nudos[j]));
                }
            }
        }
        if !destino.is_empty() {
            for (a, b, _, _) in segments.iter_mut() {
                for p in [&mut *a, &mut *b] {
                    if let Some(q) = destino.get(&clave(p)) {
                        *p = *q;
                    }
                }
            }
            // Los trazos que se quedaron en un punto, y los que ahora coinciden
            // con otro, sobran: aguas abajo el duplicado hace PANICAR a
            // `editor_core::import`.
            let mut vistos: std::collections::HashSet<((i64, i64), (i64, i64))> =
                std::collections::HashSet::new();
            segments.retain(|(a, b, _, _)| {
                let (mut p, mut q) = (clave(a), clave(b));
                if p == q {
                    return false;
                }
                if q < p {
                    std::mem::swap(&mut p, &mut q);
                }
                vistos.insert((p, q))
            });
        }
    }

    // PARTIDO. Un vertice que cae a <= tau del INTERIOR de un trazo que no toca
    // lo parte, igual que hace la soldadura con los extremos libres, y por la
    // misma razon: se parte por el vertice EXACTO, no por su proyeccion.
    let mut partidos = 0usize;
    let mut mayor_partido = 0.0f64;
    {
        let grado = grados(segments);
        let mut nudos: Vec<(f64, f64)> = segments
            .iter()
            .flat_map(|(a, b, _, _)| [*a, *b])
            .filter(|p| grado.get(&clave(p)).copied().unwrap_or(0) >= 2)
            .collect();
        nudos.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.total_cmp(&q.1)));
        nudos.dedup_by(|p, q| clave(p) == clave(q));
        // Una curva que sale de la punta de un trazo casi en su misma direccion va pegada a el un
        // rato. No lo cruza: partirlo por ella pondria un monte encima de un valle.
        let mut vecinos: std::collections::HashMap<(i64, i64), Vec<ColoredSeg>> =
            std::collections::HashMap::new();
        for &(a, b, k, h) in segments.iter() {
            vecinos.entry(clave(&a)).or_default().push((a, b, k, h));
            vecinos.entry(clave(&b)).or_default().push((b, a, k, h));
        }
        let sale_de_la_punta = |a: (f64, f64), b: (f64, f64), k: CreaseAssignment| {
            let mut rozan = std::collections::HashSet::from([clave(&a), clave(&b)]);
            let mut pendientes = vec![a, b];
            while let Some(p) = pendientes.pop() {
                for (_, q, otro, _) in vecinos.get(&clave(&p)).into_iter().flatten() {
                    if *otro != k && proyectar(*q, a, b).1 <= tau && rozan.insert(clave(q)) {
                        pendientes.push(*q);
                    }
                }
            }
            rozan
        };
        let mut resultado: Vec<ColoredSeg> = Vec::with_capacity(segments.len());
        for (a, b, k, h) in segments.iter() {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l2 = dx * dx + dy * dy;
            let mut cortes: Vec<(f64, (f64, f64), f64)> = Vec::new();
            for p in nudos.iter() {
                let (q, d) = proyectar(*p, *a, *b);
                if l2 <= 0.0 || d > tau || dist(&q, a) <= tau || dist(&q, b) <= tau {
                    continue;
                }
                cortes.push((((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2, *p, d));
            }
            if !cortes.is_empty() {
                let rozan = sale_de_la_punta(*a, *b, *k);
                cortes.retain(|c| !rozan.contains(&clave(&c.1)));
            }
            if cortes.is_empty() {
                resultado.push((*a, *b, *k, *h));
                continue;
            }
            cortes.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut cadena = vec![*a];
            for (_, p, d) in cortes {
                if clave(&p) == clave(cadena.last().expect("la cadena arranca con un punto")) {
                    continue;
                }
                cadena.push(p);
                partidos += 1;
                mayor_partido = mayor_partido.max(d);
            }
            cadena.push(*b);
            for tramo in cadena.windows(2) {
                resultado.push((tramo[0], tramo[1], *k, *h));
            }
        }
        *segments = resultado;
    }

    // Dos vertices a un pelo unidos a la vez por un monte y por un valle son el mismo, dibujado
    // mas de una vez: el papel no tiene sitio para dos pliegues contrarios ahi.
    loop {
        let mut entre: std::collections::HashMap<_, CreaseAssignment> = Default::default();
        let doble = segments.iter().find_map(|(a, b, k, _)| {
            let (p, q) = (clave(a).min(clave(b)), clave(a).max(clave(b)));
            let antes = *entre.entry((p, q)).or_insert(*k);
            (antes != *k && dist(a, b) <= 2.0 * tau).then_some((*a, *b))
        });
        let Some((a, b)) = doble else { break };
        for (p, q, ..) in segments.iter_mut() {
            for punta in [p, q] {
                if clave(punta) == clave(&b) {
                    *punta = a;
                }
            }
        }
        segments.retain(|(p, q, ..)| clave(p) != clave(q));
        fusionados += 1;
        mayor_fusion = mayor_fusion.max(dist(&a, &b));
    }
    (fusionados, mayor_fusion, partidos, mayor_partido)
}

#[cfg(test)]
pub(crate) mod fixtures {
    //! PDF sintéticos compartidos por los tests de este módulo y de `importers`.

    /// PDF minimo con un content stream: lo que usan los tests de curado.
    pub(crate) fn pdf_de(contenido: &str) -> Vec<u8> {
        format!("%PDF-1.3\n<< /Length {} >>\nstream\n{}\nendstream\n", contenido.len(), contenido)
            .into_bytes()
    }

    /// Un patrón ESTRUCTURAL de Lang en pequeño: contorno negro, cuatro verticales verdes, dos
    /// horizontales rojas, una azul y una marrón (los CMYK del `dragon.pdf`), y una línea gris.
    /// Cada recta conserva su color de punta a punta: 16 cruces de grado 4, ninguno 3-1.
    pub(crate) fn lang_sintetico(con_gris: bool) -> String {
        let mut c = String::from("0 0 0 1 K [] 0 d\n0 0 m 100 0 l 100 100 l 0 100 l h S\n");
        c.push_str("0.68 0 0.9 0 K\n");
        for x in [20, 40, 60, 80] {
            c.push_str(&format!("{x} 0 m {x} 100 l S\n"));
        }
        c.push_str("0 0.87 0.83 0 K\n0 20 m 100 20 l S\n0 80 m 100 80 l S\n");
        c.push_str("0.65 0.55 0 0 K\n0 40 m 100 40 l S\n");
        c.push_str("0.28 0.42 0.57 0 K\n0 60 m 100 60 l S\n");
        if con_gris {
            c.push_str("0 0 0 0.5 K\n12.5 3.25 m 87.5 9.75 l S\n");
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{lang_sintetico, pdf_de};
    use super::*;
    use engine::assignment::role::CreaseRole;
    use engine::cp::CreaseAssignment;

    /// GARANTIZA que un PDF que solo envuelve una captura se lee como la captura, y que uno sin lineas
    /// ni imagen legible dice que no las tiene, aunque traiga rectangulos de fondo.
    #[test]
    fn un_pdf_que_envuelve_una_imagen_se_lee_como_imagen() {
        use crate::registry::{ImportInput, ImportOutcome, Importer};
        use engine::planar::SegmentAssignment::{Mountain, Valley};
        use std::io::Write;
        let mut doc = editor_core::document::EditorDocument::new(4.0, 4).unwrap();
        for (a, b, kind) in [
            ((1.0, 0.0), (1.0, 4.0), Mountain),
            ((3.0, 0.0), (3.0, 4.0), Valley),
            ((0.0, 2.0), (4.0, 2.0), Mountain),
        ] {
            doc.add_crease(a, b, kind).unwrap();
        }
        let png = crate::raster::to_png(&doc, &Default::default()).unwrap();
        let image = crate::raster_import::decode_png(&png).unwrap();
        let zip = |data: &[u8]| {
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
            z.write_all(data).unwrap();
            z.finish().unwrap()
        };
        let object = |dict: &str, data: &[u8]| {
            let data = zip(data);
            let head = format!("4 0 obj\n<<{dict} /Length {}>>\nstream\n", data.len());
            [head.as_bytes(), &data, b"\nendstream\nendobj\n"].concat()
        };
        let rgb: Vec<u8> = image.rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        let page = object("", b"1 1 1 rg 0 0 500 500 re f q 500 0 0 500 0 0 cm /X6 Do Q");
        let picture = |bits: u8| {
            let dict = format!(
                "/Type /XObject /Subtype /Image /Width {} /Height {} /BitsPerComponent {bits} \
                 /ColorSpace /DeviceRGB /Filter /FlateDecode",
                image.width, image.height
            );
            [b"%PDF-1.7\n".as_slice(), &object(&dict, &rgb), &page].concat()
        };
        let read = |bytes: &[u8]| {
            crate::importers::PdfImporter.import(&ImportInput { bytes, text: None, name: None })
        };
        let Ok(ImportOutcome::Pattern(got)) = read(&picture(8)) else { panic!("se lee") };
        let want = crate::raster_import::parse_image(&image).unwrap();
        assert_eq!(got.cp.creases.len(), want.cp.creases.len());
        assert!(got.cp.creases.len() > 20 && !got.warnings.is_empty(), "y se avisa");

        assert!(parse_pdf(&picture(8)).is_err_and(|e| e == PdfError::NoVectorContent));
        assert!(read(&picture(16)).is_err(), "una imagen que no se sabe leer no se adivina");
    }

    /// Una circunferencia como la escribe cualquier programa: cuatro cúbicas.
    fn circulo(cx: f64, cy: f64, r: f64) -> String {
        let k = 0.5522847498 * r;
        let (e, n, o, s) = (cx + r, cy + r, cx - r, cy - r);
        format!(
            "{e} {cy} m {e} {} {} {n} {cx} {n} c {} {n} {o} {} {o} {cy} c \
             {o} {} {} {s} {cx} {s} c {} {s} {e} {} {e} {cy} c h",
            cy + k,
            cx + k,
            cx - k,
            cy + k,
            cy - k,
            cx - k,
            cx + k,
            cy - k
        )
    }

    /// GARANTIZA que un PDF con curvas entra entero: papel redondo, un anillo que los radios
    /// parten donde lo tocan, y las curvas de un logotipo fuera.
    #[test]
    fn un_pdf_con_curvas_entra_entero() {
        use editor_core::import::{
            document_from_crease_pattern_with, ImportOptions, PaperFallback,
        };
        let mut c = format!("0 0 0 RG {} S\n", circulo(50.0, 50.0, 50.0));
        c += &format!("1 0 0 RG {} S\n0 0 1 RG\n", circulo(50.0, 50.0, 30.0));
        for k in 0..6 {
            let (s, x) = (k as f64 * 60.0 + 11.0).to_radians().sin_cos();
            c += &format!("50 50 m {} {} l S\n", 50.0 + 50.0 * x, 50.0 + 50.0 * s);
        }
        c += "0 0 0 RG 101 2 m 102 2 103 3 103 4 c 103 5 102 6 v 101 6 101 5 y S\n";
        let out = parse_pdf(&pdf_de(&c)).expect("importa");
        assert!(out.notes.contains(&PdfNote::CurvedCreases { count: 1 }), "{:?}", out.notes);
        assert!(out.notes.contains(&PdfNote::CurvesIgnored { count: 1 }), "{:?}", out.notes);
        for c in out.cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Mountain) {
            for v in [c.v0, c.v1] {
                let p = out.cp.vertices[v].position;
                let r = (p.x - 50.0).hypot(p.y - 50.0);
                assert!((r - 30.0).abs() < 0.03, "un punto del anillo a {r}");
            }
        }
        let options = ImportOptions {
            grid_divisions: 8,
            paper_fallback: PaperFallback::BoundingBox,
            roles: None,
        };
        let doc = document_from_crease_pattern_with(&out.cp, &options).expect("se abre").document;
        assert!(editor_core::round::circle_of(&doc.paper_outline()).is_some(), "papel redondo");
        let cp = doc.to_crease_pattern().expect("el motor lo acepta");
        assert_eq!(cp.faces.len(), 12, "seis gajos partidos por el anillo");
    }

    /// GARANTIZA que `v` e `y`, las cúbicas con un control repetido, se leen como lo que son.
    #[test]
    fn las_cubicas_abreviadas_se_leen() {
        let contorno = "0 0 0 RG 0 0 m 100 0 l 100 100 l 0 100 l h S\n1 0 0 RG ";
        for (corta, larga) in [
            ("0 50 m 50 90 100 50 v S\n", "0 50 m 0 50 50 90 100 50 c S\n"),
            ("0 50 m 50 90 100 50 y S\n", "0 50 m 50 90 100 50 100 50 c S\n"),
        ] {
            let leer = |c: &str| {
                let out = parse_pdf(&pdf_de(&format!("{contorno}{c}"))).expect("importa");
                out.cp.vertices.iter().map(|v| v.position).collect::<Vec<_>>()
            };
            let (a, b) = (leer(corta), leer(larga));
            assert!(a.len() > 12);
            assert_eq!(a, b, "{corta}");
        }
    }

    /// GARANTIZA que el color CMYK se lee. Es EL caso real, no un extra.
    ///
    /// MEDIDO en el `dragon_drop` de Lang: el fichero no trae NI UN color RGB
    /// —cero `RG`, cero `G`— y pinta sus 305 tramos con el operador `K`, que es
    /// CMYK. Sin esto, todo entra negro y la asignacion se INVENTA: el patron
    /// llegaba con 222 «montanas» donde el fichero dice rojo 94 (montana), azul
    /// 81 (valle), verde 55 y marron 67 (por guion) y negro 6 (contorno).
    ///
    /// Los colores del test son los del fichero, exactos.
    #[test]
    fn el_color_cmyk_del_pdf_de_lang_se_lee() {
        // El negro va como CONTORNO CERRADO: un trazo negro suelto es una
        // anotacion por las reglas de este importador, y con razon.
        let contenido = concat!(
            "0 0.87 0.83 0 K []0 d
",
            "10 10 m 90 90 l S
",
            "0.65 0.55 0 0 K
",
            "10 90 m 90 10 l S
",
            "0 0 0 1 K
",
            "0 0 m 100 0 l 100 100 l 0 100 l 0 0 l S
",
        );
        let pdf = format!(
            "%PDF-1.3
<< /Length {} >>
stream
{}
endstream
",
            contenido.len(),
            contenido
        );
        let out = parse_pdf(pdf.as_bytes()).expect("importa");
        let cuenta =
            |a: CreaseAssignment| out.cp.creases.iter().filter(|c| c.assignment == a).count();
        assert_eq!(
            cuenta(CreaseAssignment::Mountain),
            1,
            "el rojo CMYK (0,0.87,0.83,0) es montana"
        );
        assert_eq!(cuenta(CreaseAssignment::Valley), 1, "el azul CMYK (0.65,0.55,0,0) es valle");
        assert!(
            (largo(&out, CreaseAssignment::Border) - 400.0).abs() < 1e-9,
            "el negro CMYK (0,0,0,1) es el contorno del papel: perimetro 400, no {}",
            largo(&out, CreaseAssignment::Border)
        );
        assert!(
            !out.notes.iter().any(|n| matches!(n, PdfNote::SolidBlackAsMountain { .. })),
            "con los colores leidos no hace falta adivinar nada: {:?}",
            out.notes
        );
    }

    /// GARANTIZA que un GRIS NEUTRO es una linea AUXILIAR y no un pliegue.
    ///
    /// En el `dragon_drop` de Lang hay dos tramos en gris al 50 % (`0 0 0 0.5 K`)
    /// entre 305. No son pliegues: son referencias de construccion. Colarlos como
    /// montana mete en el patron dos pliegues que el autor no dibujo, y eso
    /// cambia lo que el motor pliega.
    #[test]
    fn el_gris_neutro_es_auxiliar_y_no_pliega() {
        let contenido = concat!(
            "0 0.87 0.83 0 K []0 d
",
            "0 0 m 100 0 l S
",
            "0 0 0 0.5 K
",
            "0 10 m 100 10 l S
",
        );
        let pdf = format!(
            "%PDF-1.3
<< /Length {} >>
stream
{}
endstream
",
            contenido.len(),
            contenido
        );
        let out = parse_pdf(pdf.as_bytes()).expect("importa");
        let pliega = |c: &&Crease| c.assignment != CreaseAssignment::Flat;
        assert_eq!(out.cp.creases.iter().filter(pliega).count(), 1, "solo el rojo es pliegue");
        assert_eq!(out.cp.creases.len(), 2, "el gris entra, como referencia que no pliega");
        assert!(
            out.notes.iter().any(|n| matches!(n, PdfNote::AuxiliaryAsReference { count: 1 })),
            "y se dice que entro como referencia: {:?}",
            out.notes
        );
    }

    /// Longitud total de los trazos de una clase. Contar TRAZOS no vale como
    /// invariante: la soldadura parte un lado del contorno en dos cuando un
    /// pliegue muere sobre el, y el contorno sigue siendo el mismo cuadrado. La
    /// longitud no cambia; el numero de trazos si.
    fn largo(out: &PdfOutcome, clase: CreaseAssignment) -> f64 {
        out.cp
            .creases
            .iter()
            .filter(|c| c.assignment == clase)
            .map(|c| {
                let (p, q) = (out.cp.vertices[c.v0].position, out.cp.vertices[c.v1].position);
                ((p.x - q.x).powi(2) + (p.y - q.y).powi(2)).sqrt()
            })
            .sum()
    }

    /// GARANTIZA que un trazo que se PASA de largo se recorta hasta el vertice
    /// por el que pasa.
    ///
    /// EL CASO REAL, el ultimo extremo suelto del `dragon_drop` de Lang: un valle
    /// dibujado 0,526 mas largo de lo debido, que atraviesa un nudo de cuatro
    /// montanas y asoma por el otro lado. El rabillo que asoma no toca nada, y
    /// `planar` lo rechaza — con razon: un pliegue que muere en papel virgen no
    /// pliega. Recortarlo es la unica lectura que respeta el dibujo.
    ///
    /// La distancia del nudo a la recta del valle es 0,0075; el rabillo, 0,526.
    /// Por eso el criterio NO es que la punta este cerca del nudo, sino que el
    /// TRAZO pase por el y lo que asoma sea un rabillo.
    #[test]
    fn un_trazo_que_se_pasa_de_largo_se_recorta_en_el_nudo() {
        // Dos montanas que mueren en (50,50) y un valle que pasa por ahi y asoma
        // 1 por arriba: un rabillo del 2,4 % de su largo.
        let contenido = concat!(
            "1 0 0 RG [] 0 d
",
            "0 0 m 50 50 l S
",
            "100 0 m 50 50 l S
",
            "0 0 1 RG
",
            "50 51 m 50 10 l S
",
        );
        let pdf = format!(
            "%PDF-1.3
<< /Length {} >>
stream
{}
endstream
",
            contenido.len(),
            contenido
        );
        let out = parse_pdf(pdf.as_bytes()).expect("importa");
        assert_eq!(out.cp.creases.len(), 3, "siguen siendo tres trazos");
        assert_eq!(out.cp.vertices.len(), 4, "el rabillo desaparece: no hay quinto vertice");
        let mut grado = vec![0usize; out.cp.vertices.len()];
        for c in out.cp.creases.iter() {
            grado[c.v0] += 1;
            grado[c.v1] += 1;
        }
        assert!(grado.contains(&3), "el nudo pasa a grado 3: {grado:?}");
    }

    /// GARANTIZA que recortar es para RABILLOS: media linea no se borra.
    ///
    /// Es la mitad negativa de la regla anterior, y la que impide que «que
    /// pliegue» se consiga a base de tirar geometria. Aqui lo que asoma es el
    /// 43 % del trazo: eso no es un rabillo de dibujo, es un pliegue que el
    /// autor dibujo y que el editor tendra que arreglar a mano.
    #[test]
    fn media_linea_no_es_un_rabillo_y_no_se_recorta() {
        let contenido = concat!(
            "1 0 0 RG [] 0 d
",
            "0 0 m 50 50 l S
",
            "100 0 m 50 50 l S
",
            "0 0 1 RG
",
            "50 80 m 50 10 l S
",
        );
        let pdf = format!(
            "%PDF-1.3
<< /Length {} >>
stream
{}
endstream
",
            contenido.len(),
            contenido
        );
        let out = parse_pdf(pdf.as_bytes()).expect("importa");
        assert_eq!(out.cp.vertices.len(), 5, "el trazo se queda entero, con su extremo suelto");
    }

    /// GARANTIZA que dos extremos sueltos a un pelo uno del otro se juntan en UN
    /// punto, no se cruzan.
    ///
    /// EL FALLO QUE CIERRA, medido en el `dragon_drop` de Lang: una recta a 45°
    /// dibujada en dos tramos, montana arriba y valle abajo, con 0,067 de salto
    /// entre ellos. Cada extremo se proyectaba sobre la RECTA DEL OTRO —son
    /// paralelas— y acababan igual de separados que al empezar, solo que
    /// cruzados. La causa: medir contra una copia y mover LOS DOS a la vez.
    ///
    /// Por eso los extremos se juntan ENTRE SI antes de proyectar sobre trazos.
    #[test]
    fn dos_extremos_sueltos_se_juntan_en_uno_y_no_se_cruzan() {
        // Dos tramos PARALELOS a 45°, con un salto de 0,01 entre el final del
        // primero y el arranque del segundo (la escala es 100: tolerancia 0,02).
        let contenido = concat!(
            "1 0 0 RG [] 0 d
",
            "0 0 m 50 50 l S
",
            "0 0 1 RG
",
            "50.01 50 m 100.01 100 l S
",
        );
        let pdf = format!(
            "%PDF-1.3
<< /Length {} >>
stream
{}
endstream
",
            contenido.len(),
            contenido
        );
        let out = parse_pdf(pdf.as_bytes()).expect("importa");
        assert_eq!(out.cp.creases.len(), 2, "siguen siendo dos tramos");
        assert_eq!(
            out.cp.vertices.len(),
            3,
            "tres vertices: el encuentro es UNO, no dos que se rozan"
        );
        let mut grado = vec![0usize; out.cp.vertices.len()];
        for c in out.cp.creases.iter() {
            grado[c.v0] += 1;
            grado[c.v1] += 1;
        }
        assert!(grado.contains(&2), "el encuentro tiene grado 2: {grado:?}");
    }

    /// GARANTIZA que un extremo que muere SOBRE otro trazo lo PARTE.
    ///
    /// Curar el hueco no basta. Mover el extremo encima del anfitrion lo deja
    /// apoyado en un trazo que NADIE ha partido, y ahi se queda colgando: en un
    /// PDF los cruces no son vertices, y `engine::planar` solo resuelve el
    /// encuentro si cae dentro de `RELATIVE_EPSILON` (1e-12 relativo), cinco
    /// ordenes de magnitud por debajo del ruido de un dibujo real.
    ///
    /// Medido en el `dragon_drop` de Lang: 17 extremos sueltos por dentro, 16 de
    /// ellos a menos del 0,02 % de la escala. Eran encuentros sin partir.
    #[test]
    fn un_extremo_que_muere_sobre_un_trazo_lo_parte() {
        // Una horizontal larga y una vertical que muere en su mitad, con un
        // microhueco de dibujo (0,01 sobre una escala de 100).
        let contenido = concat!("1 0 0 RG [] 0 d\n", "0 0 m 100 0 l S\n", "50 0.01 m 50 100 l S\n");
        let pdf = format!(
            "%PDF-1.3\n<< /Length {} >>\nstream\n{}\nendstream\n",
            contenido.len(),
            contenido
        );
        let out = parse_pdf(pdf.as_bytes()).expect("importa");

        assert_eq!(out.cp.creases.len(), 3, "el anfitrion se parte en el punto de encuentro");
        let mut grado = vec![0usize; out.cp.vertices.len()];
        for c in out.cp.creases.iter() {
            grado[c.v0] += 1;
            grado[c.v1] += 1;
        }
        assert!(
            grado.contains(&3),
            "el encuentro es un vertice de grado 3, no dos trazos que se rozan: {grado:?}"
        );
        assert_eq!(out.cp.vertices.len(), 4, "cuatro vertices: tres puntas y el encuentro");
    }

    /// GARANTIZA que la soldadura NO inventa uniones: un extremo que muere LEJOS
    /// de todo sigue colgando, y el anfitrion sigue entero.
    ///
    /// Es la mitad negativa de la regla anterior. Sin ella, subir la tolerancia
    /// hasta que «todo pliegue» pasaria inadvertido, y soldar un hueco real es
    /// inventar un pliegue que el autor no dibujo.
    #[test]
    fn un_hueco_de_verdad_no_se_suelda() {
        // La vertical se queda a 5 de la horizontal: un 5 % de la escala.
        let contenido = concat!("1 0 0 RG [] 0 d\n", "0 0 m 100 0 l S\n", "50 5 m 50 100 l S\n");
        let pdf = format!(
            "%PDF-1.3\n<< /Length {} >>\nstream\n{}\nendstream\n",
            contenido.len(),
            contenido
        );
        let out = parse_pdf(pdf.as_bytes()).expect("importa");
        assert_eq!(out.cp.creases.len(), 2, "no hay nada que partir: el hueco es real");
    }

    /// GARANTIZA que el negro CONTINUO del interior es una MONTANA, no un
    /// borde.
    ///
    /// Medido sobre el `dragon_drop` de Lang: usa negro continuo para las
    /// montanas y negro discontinuo para los valles, y entraba con 0 montanas
    /// y 170 «bordes». Un contorno de papel son CUATRO lados; 170 no es un
    /// contorno. Lo que esta dentro del papel y va continuo es una montana.
    #[test]
    fn el_negro_continuo_de_dentro_es_montana_no_borde() {
        let contenido = concat!(
            "0 0 0 RG [] 0 d
",
            "0 0 m 100 0 l 100 100 l 0 100 l 0 0 l S
",
            "30 0 m 30 100 l S
",
            "0 0 0 RG [2 2] 0 d
",
            "70 0 m 70 100 l S
",
        );
        let pdf = format!(
            "%PDF-1.3
<< /Length {} >>
stream
{}
endstream
",
            contenido.len(),
            contenido
        );
        let out = parse_pdf(pdf.as_bytes()).expect("importa");
        let cuenta =
            |a: CreaseAssignment| out.cp.creases.iter().filter(|c| c.assignment == a).count();
        assert_eq!(cuenta(CreaseAssignment::Valley), 1, "el discontinuo es valle");
        assert_eq!(
            cuenta(CreaseAssignment::Mountain),
            1,
            "el continuo de DENTRO es montana, no borde"
        );
        assert!(
            (largo(&out, CreaseAssignment::Border) - 400.0).abs() < 1e-9,
            "el borde sigue siendo el contorno del cuadrado: perimetro 400, no {}",
            largo(&out, CreaseAssignment::Border)
        );
    }

    /// GARANTIZA que una ANOTACION suelta no se cuela como borde del papel.
    ///
    /// Medido sobre un PDF real de Lang: su firma va dibujada en negro, cae en
    /// la clase borde y hace dos destrozos a la vez — estira el papel casi 20
    /// unidades y rompe `border_loop`, que exige grado 2 en cada vertice de
    /// borde. El patron acababa sin planarizar, con pliegues colgando.
    ///
    /// Se podan los trazos de borde con un extremo LIBRE, repetidamente: un
    /// contorno cerrado sobrevive porque todos sus vertices tienen grado 2.
    #[test]
    fn una_anotacion_suelta_no_se_cuela_como_borde() {
        // Un cuadrado negro cerrado, un pliegue rojo dentro, y una firma negra
        // suelta por debajo del papel.
        let contenido = concat!(
            "0 0 0 RG [] 0 d
",
            "0 0 m 100 0 l 100 100 l 0 100 l 0 0 l S
",
            "1 0 0 RG
",
            "50 0 m 50 100 l S
",
            "0 0 0 RG
",
            "10 -20 m 40 -20 l S
",
        );
        let pdf = format!(
            "%PDF-1.3
<< /Length {} >>
stream
{}
endstream
",
            contenido.len(),
            contenido
        );
        let out = parse_pdf(pdf.as_bytes()).expect("importa");
        let ys: Vec<f64> = out.cp.vertices.iter().map(|v| v.position.y).collect();
        let min_y = ys.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(
            min_y >= -0.001,
            "la firma suelta a y=-20 debe podarse; el papel empieza en 0: {min_y}"
        );
        assert!(
            (largo(&out, CreaseAssignment::Border) - 400.0).abs() < 1e-9,
            "sobrevive el cuadrado y nada mas: perimetro 400, no {}",
            largo(&out, CreaseAssignment::Border)
        );
    }

    /// Grado de cada vertice del resultado.
    fn grados(out: &PdfOutcome) -> Vec<usize> {
        let mut grado = vec![0usize; out.cp.vertices.len()];
        for c in out.cp.creases.iter() {
            grado[c.v0] += 1;
            grado[c.v1] += 1;
        }
        grado
    }

    /// GARANTIZA que un vertice de grado 2 que cae a un pelo de un trazo SIN
    /// tocarlo PARTE ese trazo.
    ///
    /// EL CASO REAL del `dragon_drop` de Lang: 137 pliegues de menos de 0,01 los
    /// crea la planarizacion cuando un vertice cae a <= 0,075 de otro trazo sin
    /// tocarlo. El curado de extremos solo mira los de grado 1, y estos tienen
    /// grado 2: dos pliegues en V que no se enganchan al anfitrion.
    #[test]
    fn un_vertice_que_cae_a_un_pelo_de_un_trazo_lo_parte() {
        // Anfitrion horizontal y una V cuyo vertice queda 0,03 por encima, sin
        // tocarlo (escala 100).
        let contenido =
            concat!("1 0 0 RG [] 0 d\n", "0 0 m 100 0 l S\n", "0 50 m 50 0.03 l 100 50 l S\n",);
        let out = parse_pdf(&pdf_de(contenido)).expect("importa");
        assert_eq!(out.cp.creases.len(), 4, "el anfitrion se parte en el vertice: 2 + 2");
        assert!(grados(&out).contains(&4), "el vertice es de grado 4: {:?}", grados(&out));
        assert!(
            out.notes.iter().any(|n| matches!(
                n,
                PdfNote::SplitAtNearbyVertex { count: 1, longest } if (*longest - 0.03).abs() < 1e-9
            )),
            "y se dice cuantos y cuanto se movio: {:?}",
            out.notes
        );
    }

    /// GARANTIZA que dos vertices de grado 2 a un pelo uno del otro se FUNDEN.
    #[test]
    fn dos_vertices_de_grado_dos_a_un_pelo_se_funden() {
        let contenido = concat!(
            "1 0 0 RG [] 0 d\n",
            "0 0 m 50 50 l 100 0 l S\n",
            "0 100 m 50.03 50 l 100 100 l S\n",
        );
        let out = parse_pdf(&pdf_de(contenido)).expect("importa");
        assert_eq!(out.cp.creases.len(), 4, "siguen siendo cuatro trazos");
        assert_eq!(out.cp.vertices.len(), 5, "cuatro puntas y UN centro, no dos que se rozan");
        assert!(grados(&out).contains(&4), "el centro es de grado 4: {:?}", grados(&out));
        assert!(
            out.notes.iter().any(|n| matches!(
                n,
                PdfNote::MergedNearbyVertices { count: 1, longest } if (*longest - 0.03).abs() < 1e-9
            )),
            "se dice cuantos y el mayor desplazamiento: {:?}",
            out.notes
        );
    }

    /// GARANTIZA que la tolerancia es RELATIVA al dibujo: el mismo patron diez
    /// veces mayor (y su imprecision tambien) se cura igual, y uno diez veces
    /// menor, con el mismo salto proporcional, tambien.
    #[test]
    fn la_tolerancia_de_vertices_es_relativa_al_dibujo() {
        for k in [0.1f64, 10.0] {
            let contenido = format!(
                "1 0 0 RG [] 0 d\n0 0 m {} 0 l S\n0 {} m {} {} l {} {} l S\n",
                100.0 * k,
                50.0 * k,
                50.0 * k,
                0.03 * k,
                100.0 * k,
                50.0 * k
            );
            let out = parse_pdf(&pdf_de(&contenido)).expect("importa");
            assert_eq!(out.cp.creases.len(), 4, "escala {k}: el anfitrion se parte");
        }
    }

    /// GARANTIZA que un vertice LEJANO (3 % del dibujo) queda intacto: dos
    /// rasgos distintos no se funden ni se parten.
    #[test]
    fn un_vertice_lejano_queda_intacto() {
        let contenido = concat!(
            "1 0 0 RG [] 0 d\n",
            "0 0 m 50 50 l 100 0 l S\n",
            "0 100 m 50 53 l 100 100 l S\n",
        );
        let out = parse_pdf(&pdf_de(contenido)).expect("importa");
        assert_eq!(out.cp.vertices.len(), 6, "dos centros distintos: 4 puntas + 2");
        assert_eq!(out.cp.creases.len(), 4);
        assert!(
            !out.notes.iter().any(|n| matches!(
                n,
                PdfNote::MergedNearbyVertices { .. } | PdfNote::SplitAtNearbyVertex { .. }
            )),
            "no hay nada que decir: {:?}",
            out.notes
        );
    }

    /// GARANTIZA que un rasgo REAL a distancia mayor que la tolerancia no se
    /// toca: un vertice a 2 % del dibujo de un trazo es un rasgo del patron, y
    /// unirlo es inventar un pliegue.
    #[test]
    fn un_rasgo_real_a_mas_de_la_tolerancia_no_se_une() {
        let contenido =
            concat!("1 0 0 RG [] 0 d\n", "0 0 m 100 0 l S\n", "0 50 m 50 2 l 100 50 l S\n",);
        let out = parse_pdf(&pdf_de(contenido)).expect("importa");
        assert_eq!(out.cp.creases.len(), 3, "el anfitrion sigue entero");
        assert!(
            !out.notes.iter().any(|n| matches!(n, PdfNote::SplitAtNearbyVertex { .. })),
            "{:?}",
            out.notes
        );
    }

    /// GARANTIZA que una auxiliar GRIS que parte de un vertice bloqueante no se
    /// convierte en pliegue, pero se DICE donde esta.
    ///
    /// EL CASO REAL: los dos ultimos bloqueantes del `dragon_drop` son vertices de
    /// grado 3 sin par colineal de los que parte una linea gris de construccion.
    /// Anadirla como valle los desbloquea, pero es inventar un pliegue que el
    /// autor marco como referencia: se avisa y que decida el usuario.
    #[test]
    fn una_auxiliar_gris_en_un_vertice_bloqueante_se_senala_y_no_se_pliega() {
        let contenido = concat!(
            "1 0 0 RG [] 0 d\n",
            "0 0 m 50 50 l S\n",
            "100 10 m 50 50 l S\n",
            "40 100 m 50 50 l S\n",
            "0 0 0 0.5 K\n",
            "50 50 m 50 0 l S\n",
        );
        let out = parse_pdf(&pdf_de(contenido)).expect("importa");
        let pliegues = out.cp.creases.iter().filter(|c| c.assignment != CreaseAssignment::Flat);
        assert_eq!(pliegues.count(), 3, "la auxiliar NO es pliegue (entra como referencia)");
        let posiciones = out.notes.iter().find_map(|n| match n {
            PdfNote::AuxiliaryAtBlockingVertex { positions } => Some(positions.clone()),
            _ => None,
        });
        let posiciones = posiciones.expect("se avisa de la auxiliar en el vertice bloqueante");
        assert_eq!(posiciones.len(), 1);
        assert!((posiciones[0].0 - 50.0).abs() < 1e-6 && (posiciones[0].1 - 50.0).abs() < 1e-6);
    }

    /// Y la mitad negativa: en una T (par colineal) no bloquea nada, asi que no
    /// hay nada que senalar.
    #[test]
    fn una_auxiliar_en_un_vertice_que_no_bloquea_no_se_senala() {
        let contenido = concat!(
            "1 0 0 RG [] 0 d\n",
            "0 50 m 100 50 l S\n",
            "50 50 m 50 100 l S\n",
            "0 0 0 0.5 K\n",
            "50 50 m 50 0 l S\n",
        );
        let out = parse_pdf(&pdf_de(contenido)).expect("importa");
        assert!(
            !out.notes.iter().any(|n| matches!(n, PdfNote::AuxiliaryAtBlockingVertex { .. })),
            "{:?}",
            out.notes
        );
    }

    /// GARANTIZA que un PDF cuyos colores NO son monte/valle se DICE, en vez de
    /// entregar una asignacion inventada como si fuera del autor.
    ///
    /// EL CASO REAL, el `dragon_drop` de Lang: colorea por ESTRUCTURA (crestas
    /// rojas, bisagras azules, contornos verde y marron), no por monte/valle. Cada
    /// recta conserva su color de punta a punta, asi que en cada cruce de dos
    /// rectas sale 2-2 o 4-0 con CUALQUIER lectura de colores: medido, 0 de 196
    /// vertices de grado 4 cumplen Maekawa (3-1). Aqui, lo mismo en pequeno: tres
    /// verticales verdes continuas (montana por la regla del guion) y tres
    /// horizontales marrones a rayas (valle) se cruzan en 9 vertices 2M2V.
    #[test]
    fn colores_que_no_son_monte_valle_se_avisan() {
        let mut contenido = String::from("0 0 0 1 K [] 0 d\n0 0 m 100 0 l 100 100 l 0 100 l h S\n");
        contenido.push_str("0.68 0 0.9 0 K [] 0 d\n");
        for x in [25, 50, 75] {
            contenido.push_str(&format!("{x} 0 m {x} 100 l S\n"));
        }
        contenido.push_str("0.28 0.42 0.57 0 K [2 2] 0 d\n");
        for y in [25, 50, 75] {
            contenido.push_str(&format!("0 {y} m 100 {y} l S\n"));
        }
        let out = parse_pdf(&pdf_de(&contenido)).expect("importa");
        assert!(
            out.notes.iter().any(|n| matches!(
                n,
                PdfNote::AssignmentNotMountainValley { degree_four: 9, maekawa_ok: 0 }
            )),
            "se avisa de que la asignacion leida no es monte/valle: {:?}",
            out.notes
        );
    }

    /// La mitad negativa: un patron monte/valle de verdad (vertices 3-1) no se
    /// toca. Ocho vertices de grado 4 con tres montanas y un valle cada uno.
    #[test]
    fn un_patron_monte_valle_de_verdad_no_se_avisa() {
        // Una horizontal MONTANA de lado a lado y, en x = 50, 60, ..., 120, una
        // vertical partida: montana por arriba y valle por abajo. Cada cruce es
        // 3M1V. (Que la vertical cambie de color en el cruce es justo lo que una
        // coloracion estructural no hace.) Los cruces quedan lejos de las puntas
        // de la horizontal (mas del 20 % de su largo): el recorte de rabillos
        // trata como rabillo una punta que muere en el contorno si pasa por un
        // nudo mas cerca que eso, y aqui se mide Maekawa, no ese recorte.
        let mut contenido = String::from("0 0 0 1 K [] 0 d\n0 0 m 200 0 l 200 20 l 0 20 l h S\n");
        contenido.push_str("1 0 0 RG [] 0 d\n0 10 m 200 10 l S\n");
        for k in 5..=12 {
            let x = 10 * k;
            contenido.push_str(&format!("1 0 0 RG\n{x} 10 m {x} 20 l S\n"));
            contenido.push_str(&format!("0 0 1 RG\n{x} 10 m {x} 0 l S\n"));
        }
        let out = parse_pdf(&pdf_de(&contenido)).expect("importa");
        assert_eq!(
            maekawa_de_grado_cuatro(&out.cp),
            Some((8, 8)),
            "se mide de verdad (no pasa por no planarizar): 8 de grado 4, los 8 cumplen"
        );
        assert!(
            !out.notes.iter().any(|n| matches!(n, PdfNote::AssignmentNotMountainValley { .. })),
            "un patron 3-1 no es sospechoso: {:?}",
            out.notes
        );
    }

    /// El PDF REAL de Lang, medido de extremo a extremo (planarizado y todo). Es
    /// `#[ignore]` porque el fichero es del usuario y no vive en el repo.
    #[test]
    #[ignore = "necesita dragon_drop_cp.pdf en ORIGAMI_IMG_DIR"]
    fn el_dragon_de_lang_queda_con_pocos_vertices_bloqueantes() {
        let dir = std::env::var_os("ORIGAMI_IMG_DIR").expect("define ORIGAMI_IMG_DIR");
        let ruta = std::path::PathBuf::from(dir).join("dragon_drop_cp.pdf");
        let bytes = std::fs::read(ruta).expect("el PDF del dragon");
        let out = parse_pdf(&bytes).expect("importa");
        let imp = editor_core::import::document_from_crease_pattern_with(
            &out.cp,
            &editor_core::import::ImportOptions {
                grid_divisions: 1,
                paper_fallback: editor_core::import::PaperFallback::BoundingBox,
                roles: None,
            },
        )
        .expect("documento");
        let cp = imp.document.to_crease_pattern().expect("planariza");
        let bloqueantes = engine::bar_hinge::rigid_blocking_vertices(&cp);
        let micro = cp
            .creases
            .iter()
            .filter(|c| {
                let (p, q) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
                (p - q).norm() < 0.01
            })
            .count();
        eprintln!(
            "DRAGON bloqueantes={} pliegues={} micro<0.01={} notas={:?}",
            bloqueantes.len(),
            cp.creases.len(),
            micro,
            out.notes
        );
        // Medido: 66 antes de la fase de vertices, 6 despues. Los 6 son los dos de
        // grado 3 con una auxiliar gris (senalados en una nota) y cuatro cuya
        // separacion (0,485 a 0,88) ya es rasgo del dibujo y no se une.
        assert_eq!(bloqueantes.len(), 6, "bloqueantes: {}", bloqueantes.len());
        assert_eq!(micro, 0, "ya no quedan microtramos < 0,01");
        assert!(
            out.notes.iter().any(|n| matches!(
                n,
                PdfNote::AuxiliaryAtBlockingVertex { positions } if positions.len() == 2
            )),
            "las dos auxiliares grises se senalan: {:?}",
            out.notes
        );
        assert!(out.notes.iter().any(|n| matches!(n, PdfNote::SplitAtNearbyVertex { .. })));
        assert!(out.notes.iter().any(|n| matches!(n, PdfNote::MergedNearbyVertices { .. })));
    }

    /// GARANTIZA EL CIRCULO con el propio export: lo que escribe [`crate::pdf`]
    /// vuelve a entrar con las mismas asignaciones. Es el caso que obliga a
    /// interpretar la pila de estado grafico (`q`/`Q`/`cm`), porque el export
    /// emite la geometria dentro de transformaciones.
    #[test]
    fn lo_que_exporta_este_proyecto_en_pdf_vuelve_a_entrar() {
        use editor_core::document::EditorDocument;
        use engine::planar::SegmentAssignment;

        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.add_crease((0.5, 0.0), (0.5, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();

        // Perfil COLOR y sin leyenda: el perfil de Impresion pinta montana y
        // valle los dos en negro (ambiguo, se avisa aparte) y la leyenda dibuja
        // trazos de muestra que NO son pliegues del patron.
        let bytes = crate::pdf::to_pdf(
            &d,
            &crate::pdf::PdfOptions {
                profile: crate::style::ExportProfile::Color,
                legend: false,
                ..Default::default()
            },
        );
        let out = parse_pdf(&bytes).expect("el PDF que exportamos re-entra");

        let cuenta =
            |a: CreaseAssignment| out.cp.creases.iter().filter(|c| c.assignment == a).count();
        assert_eq!(cuenta(CreaseAssignment::Mountain), 1, "la montana vuelve como montana");
        assert_eq!(cuenta(CreaseAssignment::Valley), 1, "el valle vuelve como valle");
    }

    /// 7.6: solo se descarta el contenido marcado con la etiqueta PROPIA de la leyenda del
    /// export ([`crate::pdf::LEGEND_TAG`]), con lo que lleve anidado; lo que sigue a su `EMC` se
    /// lee, y el contenido marcado de un PDF ajeno (`/Artifact`, `/OC … BDC`) se lee igual que
    /// si no estuviera marcado.
    #[test]
    fn solo_la_leyenda_propia_se_descarta() {
        use crate::pdf::LEGEND_TAG;
        let cuadro = "0 0 0 RG [] 0 d\n0 0 m 100 0 l 100 100 l 0 100 l h S\n";
        let rojo = |x: i32| format!("1 0 0 RG\n{x} 0 m {x} 100 l S\n");
        let montanas = |c: &str| {
            let out = parse_pdf(&fixtures::pdf_de(c)).expect("importa");
            out.cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Mountain).count()
        };
        // La leyenda en MEDIO: no aporta, y su `EMC` la cierra (lo de despues se lee).
        let propia =
            format!("{cuadro}{}/{LEGEND_TAG} BMC\n{}EMC\n{}", rojo(20), rojo(40), rojo(60));
        assert_eq!(montanas(&propia), 2, "20 y 60; la 40 es de la leyenda");
        // Lo anidado DENTRO de la leyenda tambien es leyenda.
        let anidada = format!(
            "{cuadro}/{LEGEND_TAG} BMC\n/Artifact BMC\n{}EMC\n{}EMC\n{}",
            rojo(20),
            rojo(40),
            rojo(60)
        );
        assert_eq!(montanas(&anidada), 1, "solo la 60, fuera de la leyenda");
        // Etiquetas AJENAS: se leen como si no estuvieran.
        for envoltorio in ["/Artifact BMC", "/OC /MC0 BDC", "/Span << /ActualText (x) >> BDC"] {
            let c = format!("{cuadro}{envoltorio}\n{}{}EMC\n", rojo(20), rojo(40));
            assert_eq!(montanas(&c), 2, "{envoltorio}: contenido marcado ajeno");
        }
    }
    // ---- Roles (lote 5) ------------------------------------------------------------------

    /// El índice del pliegue que va de `p` a `q` (en cualquier sentido).
    fn pliegue_de(out: &PdfOutcome, p: (f64, f64), q: (f64, f64)) -> Option<usize> {
        let pos = |v: usize| (out.cp.vertices[v].position.x, out.cp.vertices[v].position.y);
        let cerca =
            |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6;
        out.cp.creases.iter().position(|c| {
            let (a, b) = (pos(c.v0), pos(c.v1));
            (cerca(a, p) && cerca(b, q)) || (cerca(a, q) && cerca(b, p))
        })
    }

    /// El rol del pliegue que va de `p` a `q`, o `None` si no existe.
    fn rol_de(out: &PdfOutcome, p: (f64, f64), q: (f64, f64)) -> Option<CreaseRole> {
        pliegue_de(out, p, q).map(|i| out.roles[i])
    }

    /// Cuántos pliegues llevan cada rol.
    fn cuenta_roles(out: &PdfOutcome, rol: CreaseRole) -> usize {
        out.roles.iter().filter(|r| **r == rol).count()
    }

    /// GARANTIZA la clasificación de Lang: verde -> `Contour{0}`, marrón -> `Contour{1}`,
    /// rojo -> `Ridge`, azul -> `Hinge`, gris -> `Reference`, negro -> `Border`. Y que clasificar
    /// NO toca la asignación leída (sigue siendo el marcador M/V de hoy) ni la geometría.
    #[test]
    fn clasifica_roles_lang() {
        let out = parse_pdf(&pdf_de(&lang_sintetico(true))).expect("importa");
        assert!(
            out.notes.iter().any(|n| matches!(n, PdfNote::AssignmentNotMountainValley { .. })),
            "el criterio de Maekawa falla: {:?}",
            out.notes
        );
        assert_eq!(out.roles.len(), out.cp.creases.len(), "un rol por pliegue");
        for x in [20.0, 40.0, 60.0, 80.0] {
            assert_eq!(
                rol_de(&out, (x, 0.0), (x, 100.0)),
                Some(CreaseRole::Contour { parity: 0 }),
                "vertical verde x={x}"
            );
        }
        assert_eq!(rol_de(&out, (0.0, 20.0), (100.0, 20.0)), Some(CreaseRole::Ridge));
        assert_eq!(rol_de(&out, (0.0, 80.0), (100.0, 80.0)), Some(CreaseRole::Ridge));
        assert_eq!(rol_de(&out, (0.0, 40.0), (100.0, 40.0)), Some(CreaseRole::Hinge));
        assert_eq!(
            rol_de(&out, (0.0, 60.0), (100.0, 60.0)),
            Some(CreaseRole::Contour { parity: 1 })
        );
        assert_eq!(rol_de(&out, (12.5, 3.25), (87.5, 9.75)), Some(CreaseRole::Reference));
        // Todo lo que es borde en la asignación lo es en el rol, y nada más.
        for (c, r) in out.cp.creases.iter().zip(&out.roles) {
            assert_eq!(c.assignment == CreaseAssignment::Border, *r == CreaseRole::Border);
        }
        // La asignación leída no cambia: verde/rojo/marrón -> montaña, azul -> valle.
        let asig = |p, q| out.cp.creases[pliegue_de(&out, p, q).expect("existe")].assignment;
        assert_eq!(asig((0.0, 40.0), (100.0, 40.0)), CreaseAssignment::Valley);
        assert_eq!(asig((20.0, 0.0), (20.0, 100.0)), CreaseAssignment::Mountain);
    }

    /// GARANTIZA que SIN convención reconocida no hay `Contour`, `Ridge` ni `Hinge`: los
    /// pliegues quedan `Free` (el comportamiento de hoy de «Calcular montes y valles»).
    /// Dos casos: colores fuera de toda paleta, y la paleta de Lang con UN color ajeno.
    #[test]
    fn colores_ambiguos_son_libres() {
        let mut ajeno = String::from("0 0 0 1 K [] 0 d\n0 0 m 100 0 l 100 100 l 0 100 l h S\n");
        ajeno.push_str("0.5 0 0.5 RG\n");
        for x in [20, 40, 60, 80] {
            ajeno.push_str(&format!("{x} 0 m {x} 100 l S\n"));
        }
        ajeno.push_str("1 0.6 0 RG\n");
        for y in [20, 40, 60, 80] {
            ajeno.push_str(&format!("0 {y} m 100 {y} l S\n"));
        }
        let mezclado = format!("{}0.5 0 0.5 RG\n50 0 m 50 100 l S\n", lang_sintetico(false));
        for (nombre, contenido) in
            [("fuera de paleta", ajeno), ("Lang con un color ajeno", mezclado)]
        {
            let out = parse_pdf(&pdf_de(&contenido)).expect("importa");
            assert!(
                out.notes.iter().any(|n| matches!(n, PdfNote::AssignmentNotMountainValley { .. })),
                "{nombre}: la asignación no es M/V: {:?}",
                out.notes
            );
            for (c, r) in out.cp.creases.iter().zip(&out.roles) {
                let esperado = if c.assignment == CreaseAssignment::Border {
                    CreaseRole::Border
                } else {
                    CreaseRole::Free
                };
                assert_eq!(*r, esperado, "{nombre}: ningún Contour/Ridge/Hinge sin convención");
            }
            assert!(cuenta_roles(&out, CreaseRole::Free) >= 8, "{nombre}: hay pliegues libres");
        }
    }

    /// GARANTIZA que el gris NO se tira: aparece como pliegue `Flat` con rol `Reference`, con su
    /// geometría EXACTA, y los pliegues de verdad (y sus coordenadas) son los mismos con y sin él.
    #[test]
    fn gris_es_referencia_no_se_tira() {
        let con = parse_pdf(&pdf_de(&lang_sintetico(true))).expect("importa");
        let sin = parse_pdf(&pdf_de(&lang_sintetico(false))).expect("importa");
        let flats: Vec<_> =
            con.cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Flat).collect();
        assert_eq!(flats.len(), 1, "el gris es un pliegue Flat");
        let (a, b) = (con.cp.vertices[flats[0].v0].position, con.cp.vertices[flats[0].v1].position);
        assert_eq!(((a.x, a.y), (b.x, b.y)), ((12.5, 3.25), (87.5, 9.75)), "geometría exacta");
        assert_eq!(rol_de(&con, (12.5, 3.25), (87.5, 9.75)), Some(CreaseRole::Reference));
        assert!(
            con.notes.iter().any(|n| matches!(n, PdfNote::AuxiliaryAsReference { count: 1 })),
            "se dice que entró como referencia: {:?}",
            con.notes
        );
        // Lo demás NO cambia: los mismos pliegues, en el mismo orden y con los mismos vértices.
        let propios = |o: &PdfOutcome| {
            o.cp.creases
                .iter()
                .zip(&o.roles)
                .filter(|(c, _)| c.assignment != CreaseAssignment::Flat)
                .map(|(c, r)| {
                    let (a, b) = (o.cp.vertices[c.v0].position, o.cp.vertices[c.v1].position);
                    ((a.x, a.y), (b.x, b.y), c.assignment, *r)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(propios(&con), propios(&sin), "el gris no mueve nada del patrón");
        // Dibujado dos veces (y al revés), o sin largo: una sola referencia.
        let repetido = format!(
            "{}0 0 0 0.5 K
87.5 9.75 m 12.5 3.25 l S
30 30 m 30 30 l S
",
            lang_sintetico(true)
        );
        let otra = parse_pdf(&pdf_de(&repetido)).expect("importa");
        let grises = otra.cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Flat);
        assert_eq!(grises.count(), 1, "el gris repetido o degenerado no se duplica");
        assert!(
            con.cp.vertices[..sin.cp.vertices.len()]
                .iter()
                .zip(&sin.cp.vertices)
                .all(|(x, y)| x.position == y.position),
            "los vértices del patrón conservan su índice"
        );
    }
}
