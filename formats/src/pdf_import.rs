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
//! - **Las curvas (`c`, `v`, `y`) se reportan y se descartan**, igual que en
//!   [`crate::svg_import`]: el motor de este proyecto no pliega curvas.
//! - **El eje `y` NO se invierte.** El origen del PDF ya esta abajo a la
//!   izquierda, como el del documento — por eso [`crate::pdf`] es el unico
//!   export que no emite un volteo.

use std::io::Read;

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Vertex};

use crate::svg_import::Affine;

/// Resultado de [`parse_pdf`]: el patron crudo y los avisos que la UI debe
/// mostrar. Sin caras — el editor las re-deriva con `planarize`.
#[derive(Debug)]
pub struct PdfOutcome {
    pub cp: CreasePattern,
    pub notes: Vec<PdfNote>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PdfNote {
    /// Un trazo con curvas (`c`, `v`, `y`). El motor no pliega curvas: el tramo
    /// se descarta y se dice, en vez de aplanarlo e inventar geometria.
    CurvedPath,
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
    /// Trazos de borde PODADOS por tener un extremo libre: anotaciones, firmas
    /// o pies de pagina. Se dice cuantos, porque podar es destruir geometria y
    /// callarlo seria decidir por el usuario.
    PrunedAnnotation { count: usize },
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
    // El NEGRO es el contorno del papel en la leyenda de ORIPA. Ojo: en un
    // patron de libro en blanco y negro, el negro continuo es una MONTANA —
    // por eso el perfil de Impresion es ambiguo y se avisa aparte.
    ((0.0, 0.0, 0.0), CreaseAssignment::Border),
];

/// Tolerancia de color, en la misma escala 0..1.
const COLOR_TOLERANCE: f64 = 0.35;

/// Un segmento ya clasificado: sus extremos y su asignacion.
type ColoredSeg = ((f64, f64), (f64, f64), CreaseAssignment);

/// Estado grafico que nos interesa: la matriz, el color y si el trazo es
/// discontinuo.
#[derive(Debug, Clone, Copy)]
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
fn content_streams(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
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
        let mut inflated = Vec::new();
        let texto = if flate2::read::ZlibDecoder::new(raw).read_to_end(&mut inflated).is_ok() {
            String::from_utf8_lossy(&inflated).into_owned()
        } else {
            String::from_utf8_lossy(raw).into_owned()
        };
        out.push(texto);
        i = end + b"endstream".len();
    }
    out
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
    let mut segments: Vec<ColoredSeg> = Vec::new();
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
        let mut pending: Vec<((f64, f64), (f64, f64))> = Vec::new();
        let mut curva_en_el_trazo = false;

        for t in tokens {
            match t {
                Token::Num(n) => nums.push(n),
                Token::Array(vacio) => array_vacio = Some(vacio),
                Token::Op(op) => {
                    match op.as_str() {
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
                        "G" if !nums.is_empty() => {
                            let g = nums[nums.len() - 1];
                            st.color = (g, g, g);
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
                                pending.push((a, p));
                            }
                            current = Some(p);
                            vio_dibujo = true;
                        }
                        "c" | "v" | "y" => {
                            curva_en_el_trazo = true;
                            if nums.len() >= 2 {
                                current = Some(
                                    st.ctm.apply((nums[nums.len() - 2], nums[nums.len() - 1])),
                                );
                            }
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
                                pending.push((esquinas[k], esquinas[(k + 1) % 4]));
                            }
                            vio_dibujo = true;
                        }
                        "h" => {
                            if let (Some(a), Some(s)) = (current, start_point) {
                                if a != s {
                                    pending.push((a, s));
                                }
                            }
                            current = start_point;
                        }
                        "s" | "S" => {
                            if op == "s" {
                                if let (Some(a), Some(s)) = (current, start_point) {
                                    if a != s {
                                        pending.push((a, s));
                                    }
                                }
                            }
                            if curva_en_el_trazo {
                                if !notes.contains(&PdfNote::CurvedPath) {
                                    notes.push(PdfNote::CurvedPath);
                                }
                            } else {
                                let kind = classify(&st);
                                for (a, b) in pending.drain(..) {
                                    segments.push((a, b, kind));
                                }
                            }
                            pending.clear();
                            curva_en_el_trazo = false;
                            current = None;
                            start_point = None;
                        }
                        // Rellenos y recortes: no son pliegues, se descarta el
                        // trazo pendiente.
                        "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "n" | "W" | "W*" => {
                            pending.clear();
                            curva_en_el_trazo = false;
                            current = None;
                            start_point = None;
                        }
                        _ => {}
                    }
                    if !matches!(op.as_str(), "W" | "W*") {
                        nums.clear();
                        array_vacio = None;
                    }
                }
            }
        }
    }

    if !vio_dibujo {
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
        for (a, b, _) in segments.iter() {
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
        for (a, b, _) in segments.iter() {
            for p in [a, b] {
                minx = minx.min(p.0);
                maxx = maxx.max(p.0);
                miny = miny.min(p.1);
                maxy = maxy.max(p.1);
            }
        }
        let diagonal = ((maxx - minx).powi(2) + (maxy - miny).powi(2)).sqrt();
        let minimo = (diagonal * 1e-6).max(f64::MIN_POSITIVE);
        segments.retain(|(a, b, _)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() > minimo);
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
        segments.retain(|(a, b, _)| vistos.insert(clave(a, b)));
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
        for (i, (a, b, _)) in segments.iter().enumerate() {
            for p in [a, b] {
                let cruza = segments.iter().enumerate().any(|(j, (c, d, _))| {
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

    let mut podados = 0usize;
    loop {
        let mut grado: std::collections::HashMap<(i64, i64), usize> =
            std::collections::HashMap::new();
        for (a, b, k) in segments.iter() {
            if matches!(k, CreaseAssignment::Border) {
                *grado.entry((quantize(a.0), quantize(a.1))).or_default() += 1;
                *grado.entry((quantize(b.0), quantize(b.1))).or_default() += 1;
            }
        }
        let antes = segments.len();
        segments.retain(|(a, b, k)| {
            if !matches!(k, CreaseAssignment::Border) {
                return true;
            }
            let ga = grado.get(&(quantize(a.0), quantize(a.1))).copied().unwrap_or(0);
            let gb = grado.get(&(quantize(b.0), quantize(b.1))).copied().unwrap_or(0);
            (ga >= 2 || en_cruce(a)) && (gb >= 2 || en_cruce(b))
        });
        podados += antes - segments.len();
        if segments.len() == antes {
            break;
        }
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
            for (a, b, _) in segs.iter().filter(|(_, _, k)| pred(k)) {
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
            if !contiene {
                let n = segments
                    .iter()
                    .filter(|(_, _, k)| matches!(k, CreaseAssignment::Border))
                    .count();
                segments.retain(|(_, _, k)| !matches!(k, CreaseAssignment::Border));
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
    {
        let tolerancia = escala * 2e-4;
        let mut grado: std::collections::HashMap<(i64, i64), usize> =
            std::collections::HashMap::new();
        for (a, b, _) in segments.iter() {
            *grado.entry((quantize(a.0), quantize(a.1))).or_default() += 1;
            *grado.entry((quantize(b.0), quantize(b.1))).or_default() += 1;
        }
        let copia: Vec<ColoredSeg> = segments.clone();
        for (i, seg) in segments.iter_mut().enumerate() {
            for extremo in 0..2 {
                let p = if extremo == 0 { seg.0 } else { seg.1 };
                let g = grado.get(&(quantize(p.0), quantize(p.1))).copied().unwrap_or(0);
                if g != 1 {
                    continue; // ya conecta con algo
                }
                let mut mejor: Option<((f64, f64), f64)> = None;
                for (j, (a, b, _)) in copia.iter().enumerate() {
                    if j == i {
                        continue;
                    }
                    let (q, d) = proyectar(p, *a, *b);
                    if d <= tolerancia && mejor.is_none_or(|(_, md)| d < md) {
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

    // EL NEGRO CONTINUO DE DENTRO ES UNA MONTANA. Cuando el fichero usa el
    // convenio del guion (hay valles) pero no sale ni una montana, es que sus
    // montanas van en negro continuo — como el `dragon_drop` de Lang, que
    // entraba con 0 montanas y 170 «bordes». Un contorno de papel son CUATRO
    // lados: 170 no es un contorno.
    //
    // Se reclasifica lo que NO toca el borde de la caja. Lo que esta en el
    // perimetro sigue siendo borde, que es lo que un contorno es por
    // definicion: la frontera del patron.
    if !segments.iter().any(|(_, _, k)| matches!(k, CreaseAssignment::Mountain))
        && segments.iter().any(|(_, _, k)| matches!(k, CreaseAssignment::Valley))
    {
        let (mut minx, mut maxx, mut miny, mut maxy) =
            (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for (a, b, _) in segments.iter() {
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
        for (a, b, k) in segments.iter_mut() {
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
        for (a, b, _) in segments.iter() {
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
        let tolerancia = escala * 2e-4;
        let pegar = |v: &mut f64, lo: f64, hi: f64| {
            if (*v - lo).abs() <= tolerancia {
                *v = lo;
            } else if (*v - hi).abs() <= tolerancia {
                *v = hi;
            }
        };
        for (a, b, _) in segments.iter_mut() {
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
    for (a, b, assignment) in segments {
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
    }

    Ok(PdfOutcome { cp: CreasePattern { vertices, creases, faces: Vec::new() }, notes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::cp::CreaseAssignment;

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
        assert_eq!(cuenta(CreaseAssignment::Border), 4, "borde solo el contorno: cuatro lados");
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
        assert_eq!(
            out.cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Border).count(),
            4,
            "sobreviven los cuatro lados del cuadrado, nada mas"
        );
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
}
