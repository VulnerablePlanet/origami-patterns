//! Import de patrones RASTERIZADOS EN REJILLA (PNG) → `CreasePattern`.
//!
//! No es un importador de imagenes: es un importador de patrones dibujados
//! sobre una rejilla regular, con los pliegues en color. Esa distincion no es
//! una excusa, es el alcance — y esta medida sobre un patron real de 904x901
//! px antes de escribir una linea de codigo.
//!
//! ## Como funciona
//!
//! 1. Se clasifica cada pixel por color (rojo, azul, oscuro, claro).
//! 2. Se detecta el PASO de la rejilla proyectando la tinta sobre cada eje: un
//!    patron de caja tiene sus lineas en posiciones periodicas.
//! 3. Cada arista candidata de la rejilla se muestrea a lo largo de su eje y se
//!    clasifica por MAYORIA de color. Ademas de las rectas y las diagonales de
//!    celda, se leen los tramos entre nudos con pendientes racionales pequenas
//!    (hasta 3 celdas por eje: 1:2, 2:1, 1:3, 3:1, 2:3, 3:2) con un criterio mas
//!    estricto; ver [`MAX_OBLIQUE_CELLS`].
//!
//! El paso 3 es asi, y no comparando colores exactos, por una medicion: en el
//! patron real el 8,55 % de los pixeles son MEZCLAS de antialiasing — mas del
//! triple que los rojos o los azules puros. Clasificar por color exacto
//! descartaria justo los bordes de cada linea.
//!
//! ## Limites DECLARADOS (lo que NO va a funcionar)
//!
//! - **Patrones sin rejilla** (22,5 grados, metodo del arbol): sus vertices no
//!   caen en un reticulo regular. Haria falta deteccion general de rectas, que
//!   es otro proyecto.
//! - **Patrones en blanco y negro**: sin color no hay forma de distinguir
//!   montana de valle. Es el mismo limite del perfil de Impresion en
//!   [`crate::svg_import`].
//! - **Fotos y escaneos**: sombras, perspectiva, textura del papel e
//!   inclinacion. Aqui se asume una imagen generada por ordenador, recta.
//! - **JPEG**: su compresion mancha los bordes y contamina el color de las
//!   lineas finas. PNG es el formato sano para esto.
//! - **Resolucion baja**: con un paso de rejilla por debajo de unos 8 px las
//!   lineas vecinas se funden y la clasificacion deja de ser fiable.

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Vertex};

/// Una imagen ya decodificada, en RGBA de 8 bits.
pub struct Image {
    pub width: usize,
    pub height: usize,
    /// `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn pixel(&self, x: usize, y: usize) -> (u8, u8, u8, u8) {
        let i = (y * self.width + x) * 4;
        (self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3])
    }
}

/// La rejilla detectada, en pixeles de la imagen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lattice {
    pub pitch_x: f64,
    pub pitch_y: f64,
    pub origin_x: f64,
    pub origin_y: f64,
}

/// ¿Es ROJO de montana? La regla de siempre (canal alto, los otros por debajo
/// de 150) O un rojo que DOMINA a los otros dos canales por 60 o mas.
///
/// La segunda existe por una medicion: el rojo claro de muchos patrones de la
/// comunidad (229,115,115) ya pasaba, pero el AZUL equivalente de Material
/// Design (33,150,243) se quedaba fuera por tener el verde en 150 justo. La
/// dominancia mide lo que importa —que el color sea claramente de ese canal—
/// y no depende de un corte fijo en los otros dos. Solo AÑADE colores: todo lo
/// que la regla de siempre aceptaba, se sigue aceptando.
fn is_red(r: u8, g: u8, b: u8) -> bool {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    (r > 140 && g < 150 && b < 150) || (r > 140 && r - g.max(b) >= DOMINANCE)
}

/// ¿Es AZUL de valle? Ver [`is_red`].
fn is_blue(r: u8, g: u8, b: u8) -> bool {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    (b > 140 && r < 150 && g < 150) || (b > 140 && b - r.max(g) >= DOMINANCE)
}

/// Cuanto tiene que sacar un canal a los otros dos para contar como su color.
const DOMINANCE: i32 = 60;

/// `true` si el pixel es TINTA de pliegue: rojo o azul, con margen amplio a
/// proposito — los bordes de cada linea son mezclas de antialiasing, y con un
/// criterio estrecho se perderia justo el contorno de cada trazo.
fn is_ink(r: u8, g: u8, b: u8) -> bool {
    is_red(r, g, b) || is_blue(r, g, b)
}

/// Centros de los grupos de filas o columnas cuya tinta pasa del umbral.
fn peaks(counts: &[usize], fraction: f64) -> Vec<f64> {
    let max = counts.iter().copied().max().unwrap_or(0) as f64;
    if max <= 0.0 {
        return Vec::new();
    }
    let threshold = max * fraction;
    let mut out: Vec<f64> = Vec::new();
    let mut run: Vec<usize> = Vec::new();
    let flush = |run: &mut Vec<usize>, out: &mut Vec<f64>| {
        if !run.is_empty() {
            out.push(run.iter().sum::<usize>() as f64 / run.len() as f64);
            run.clear();
        }
    };
    for (i, &c) in counts.iter().enumerate() {
        if c as f64 >= threshold {
            run.push(i);
        } else {
            flush(&mut run, &mut out);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// El paso FUNDAMENTAL de una serie de picos.
///
/// NO es la media de las distancias: una linea de rejilla sin tinta deja un
/// hueco que aparece como el DOBLE del paso, y la media lo estiraria hasta un
/// valor que no existe en la imagen. Se toma la mediana del grupo de distancias
/// cercanas a la minima, que son las de celdas contiguas.
fn fundamental_pitch(values: &[f64]) -> Option<f64> {
    if values.len() < 2 {
        return None;
    }
    let mut deltas: Vec<f64> =
        values.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 1.0).collect();
    if deltas.is_empty() {
        return None;
    }
    deltas.sort_by(f64::total_cmp);
    let min = deltas[0];
    let close: Vec<f64> = deltas.iter().copied().filter(|d| *d <= min * 1.5).collect();
    close.get(close.len() / 2).copied()
}

/// Posiciones (en pixeles) de las columnas y filas con mucha tinta: las lineas
/// largas del patron.
fn ink_peaks(image: &Image) -> (Vec<f64>, Vec<f64>) {
    let mut cols = vec![0usize; image.width];
    let mut rows = vec![0usize; image.height];
    for (y, row_count) in rows.iter_mut().enumerate() {
        for (x, col_count) in cols.iter_mut().enumerate() {
            let (r, g, b, _) = image.pixel(x, y);
            if is_ink(r, g, b) {
                *col_count += 1;
                *row_count += 1;
            }
        }
    }
    (peaks(&cols, 0.3), peaks(&rows, 0.3))
}

/// Distancia maxima, en pixeles, de una linea de tinta a la de la rejilla que
/// le toca: el centro de un trazo de uno o dos pixeles con antialiasing.
const FIT_TOLERANCE_PX: f64 = 1.5;

/// Tope de divisiones que se prueban: por debajo de unos pocos pixeles por
/// celda ya no hay rejilla legible (ver [`MIN_RELIABLE_PITCH`]).
const MIN_FIT_STEP_PX: f64 = 4.0;

/// Las divisiones del papel: el N MAS PEQUENO en que TODAS las lineas de tinta
/// caen en una linea de la rejilla, y con celdas CUADRADAS.
///
/// Antes se estimaba el PASO (la mediana de las distancias cortas entre picos)
/// y se dividia el papel por el. Con el GenericMan16 de la comunidad eso fallaba
/// por dos lados, medido:
///
/// - Las posiciones de los picos son pixeles enteros, y el paso real (24,34)
///   salia 25: 779/25 → 31 divisiones en vez de 32, y el error se acumulaba
///   hasta sacar de su linea casi todas las verticales. No entraba NI UNA.
/// - Cada eje iba por su cuenta: las verticales daban 25 y las horizontales 49
///   (la horizontal a media celda es corta y no pasa el umbral de tinta). Con
///   celdas de 25x49 la diagonal de una celda no va a 45° y no casaba ninguna.
///
/// Buscar N directamente no acumula nada: con N fijado, cada linea de la
/// rejilla esta en `min + k·lado/N`, exacto. Y el MAS PEQUENO es la rejilla mas
/// gruesa que explica el dibujo entero, que es la del autor (una mas fina
/// tambien encaja, pero añade aristas que muestrear sin nada que ganar).
/// `None` si ninguna encaja: quien llama vuelve al paso estimado.
fn fit_divisions(
    peaks_x: &[f64],
    peaks_y: &[f64],
    (minx, ancho): (f64, f64),
    (miny, alto): (f64, f64),
) -> Option<(f64, f64)> {
    let encaja = |picos: &[f64], origen: f64, largo: f64, paso: f64| {
        picos
            .iter()
            .filter(|&&p| p > origen + FIT_TOLERANCE_PX && p < origen + largo - FIT_TOLERANCE_PX)
            .all(|&p| {
                let t = (p - origen) / paso;
                (t - t.round()).abs() * paso <= FIT_TOLERANCE_PX
            })
    };
    let mut nx = 1.0;
    while ancho / nx >= MIN_FIT_STEP_PX {
        let paso = ancho / nx;
        let ny = (alto / paso).round().max(1.0);
        // Celdas CUADRADAS: el alto tiene que ser un numero entero de pasos.
        if (alto - ny * paso).abs() <= FIT_TOLERANCE_PX
            && encaja(peaks_x, minx, ancho, paso)
            && encaja(peaks_y, miny, alto, alto / ny)
        {
            return Some((nx, ny));
        }
        nx += 1.0;
    }
    None
}

/// Deduce la rejilla de la propia tinta del patron. `None` si no hay
/// periodicidad reconocible: mejor no importar que inventarse un reticulo.
pub fn detect_lattice(image: &Image) -> Option<Lattice> {
    let (px, py) = ink_peaks(image);
    let pitch_x = fundamental_pitch(&px)?;
    Some(Lattice {
        pitch_x,
        // Un patron puede no tener ni una linea horizontal (o al reves): en ese
        // eje no hay periodicidad que medir y se hereda la del otro, que es la
        // hipotesis honesta para una rejilla cuadrada.
        pitch_y: fundamental_pitch(&py).unwrap_or(pitch_x),
        origin_x: px.first().copied().unwrap_or(0.0),
        origin_y: py.first().copied().unwrap_or(0.0),
    })
}

/// Resultado de [`parse_png`]: el patron crudo y los avisos que la UI debe
/// mostrar. Sin caras — el editor las re-deriva con `planarize`.
#[derive(Debug)]
pub struct RasterOutcome {
    pub cp: CreasePattern,
    pub notes: Vec<RasterNote>,
    /// Fraccion de la tinta roja y azul del dibujo que EXPLICAN los pliegues
    /// importados del mismo color (a [`COVERAGE_RADIUS_PX`]). Es la medida de
    /// si el importador ENTENDIO el dibujo. Ver [`ink_coverage`].
    pub coverage: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RasterNote {
    /// El paso detectado es tan fino que las lineas vecinas se tocan: la
    /// clasificacion por color deja de ser fiable, y se dice.
    PitchTooFine { pitch: f64 },
    /// El patron se entendio CASI entero: abre, pero una parte de su tinta
    /// (lineas fuera de la rejilla: ni rectas ni a 45 grados) no se importo.
    /// Ver [`RasterOutcome::coverage`].
    PartlyRecognized { coverage: f64 },
    /// Ni una montana ni un valle: el patron entro solo con contorno. Suele
    /// significar que venia en blanco y negro, donde el color no distingue.
    NoFolds,
    /// Tras el import quedan vertices INTERIORES con solo dos pliegues, en
    /// angulo. Ver [`angled_degree_two`].
    AngledDegreeTwo { positions: Vec<(f64, f64)> },
}

#[derive(Debug, Clone, PartialEq)]
pub enum RasterError {
    Png(String),
    /// La tinta no tiene periodicidad: el patron no esta en rejilla. Es el caso
    /// de los patrones a 22,5 grados o de metodo del arbol, y NO se aproxima:
    /// se rechaza, porque una rejilla inventada da un patron que no pliega.
    NoLattice,
    /// Ni contorno ni tinta reconocible.
    Empty,
    /// El dibujo no se entendio: los pliegues importados explican menos de
    /// [`RECOGNIZED_MIN`] de su tinta, o menos de [`PRECISE_MIN`] de su
    /// longitud cae sobre el dibujo (una escalera sobre lineas que no siguen la
    /// rejilla). Abrirlo seria enseñar un patron a medias como si fuera el
    /// patron.
    NotRecognized {
        coverage: f64,
        precision: f64,
    },
}

impl std::fmt::Display for RasterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RasterError::Png(e) => write!(f, "PNG ilegible: {e}"),
            RasterError::NoLattice => write!(
                f,
                "la imagen no tiene una rejilla regular reconocible (un patron a 22,5 grados o de metodo del arbol no cae en reticulo)"
            ),
            RasterError::Empty => {
                write!(f, "la imagen no tiene ni contorno ni pliegues reconocibles")
            }
            RasterError::NotRecognized { coverage, precision } => {
                // El mensaje nombra la medida que FALLO: con una escalera la
                // cobertura puede ser alta y lo que cae es la precision.
                if *coverage < RECOGNIZED_MIN {
                    write!(
                        f,
                        "no se reconocio el patron: solo el {:.0} % del dibujo sigue una rejilla \
                         que el importador sepa leer",
                        coverage * 100.0
                    )?;
                } else {
                    write!(
                        f,
                        "no se reconocio el patron: sus lineas no siguen la rejilla (solo el {:.0} \
                         % de lo que se leeria cae sobre el dibujo)",
                        precision * 100.0
                    )?;
                }
                write!(
                    f,
                    ". La lectura directa solo admite patrones en rejilla (lineas rectas y \
                     diagonales a 45 grados) con las montanas en rojo y los valles en azul"
                )
            }
        }
    }
}

/// Seno minimo entre dos pliegues para decir que forman ANGULO y no son uno
/// solo partido en el nudo (unos 0,6 grados).
const COLLINEAR_SIN: f64 = 1e-2;

/// Los vertices INTERIORES con exactamente dos pliegues (montana o valle) que NO son colineales, en las coordenadas del patron.
///
/// Un vertice asi tiene 0 grados de libertad al plegar en rigido: dos pliegues
/// en angulo solo pueden cerrarse plegando el papel por los dos a la vez, y
/// Kawasaki ya lo prohibe. En el Bookman, cuatro de ellos (los de las lineas
/// fuera de rejilla que no se leian) dejaban el patron PLANO en 3D. Suele
/// significar un pliegue que falta. Los de borde y los colineales (un pliegue
/// largo partido en un nudo) no cuentan, ni los puntos de un pliegue curvo.
///
/// Solo es exacto sobre un patron PLANAR (donde los cruces ya son vertices):
/// el del import crudo lo es en los nudos de la rejilla, que son los unicos
/// vertices que tiene.
pub fn angled_degree_two(cp: &CreasePattern) -> Vec<(f64, f64)> {
    let mut vecinos: Vec<Vec<usize>> = vec![Vec::new(); cp.vertices.len()];
    for c in &cp.creases {
        if !matches!(c.assignment, CreaseAssignment::Border | CreaseAssignment::Flat) {
            vecinos[c.v0].push(c.v1);
            vecinos[c.v1].push(c.v0);
        }
    }
    let curva = engine::curves::curve_points(cp);
    let mut out = Vec::new();
    for (i, v) in cp.vertices.iter().enumerate() {
        if v.is_boundary || curva[i] || vecinos[i].len() != 2 {
            continue;
        }
        let dir = |j: usize| {
            let d = cp.vertices[j].position - v.position;
            d / d.norm().max(f64::MIN_POSITIVE)
        };
        let (a, b) = (dir(vecinos[i][0]), dir(vecinos[i][1]));
        if (a.x * b.y - a.y * b.x).abs() > COLLINEAR_SIN {
            out.push((v.position.x, v.position.y));
        }
    }
    out
}

/// ¿Muere algun pliegue en mitad del papel?
fn has_loose_ends(cp: &CreasePattern) -> bool {
    let mut degree = vec![0usize; cp.vertices.len()];
    for c in &cp.creases {
        degree[c.v0] += 1;
        degree[c.v1] += 1;
    }
    cp.vertices.iter().zip(degree).any(|(v, d)| d == 1 && !v.is_boundary)
}

/// Lo que la asignacion montana/valle de un patron planar dice de su plegabilidad.
#[derive(Debug, Clone, PartialEq)]
pub struct MvDiagnosis {
    /// Vertices interiores de grado PAR (solo pliegues montana/valle) que se evaluan.
    pub even_evaluated: usize,
    /// De ellos, los que incumplen Maekawa (|M-V| != 2).
    pub maekawa_violations: usize,
    /// Posiciones de los vertices interiores con numero IMPAR de pliegues M/V: no
    /// pueden plegarse planos tal como estan dibujados.
    pub odd_vertices: Vec<(f64, f64)>,
}

/// Mide si la asignacion montana/valle de un patron PLANARIZADO es creible.
///
/// Un patron con M/V de verdad incumple Maekawa casi nunca (hutao.png: 1 de 962
/// vertices, 0,1 %). Uno cuyos colores marcan TIPOS de pliegue y no montana/
/// valle (el dragon de Lang en PDF) hace que el importador invente la
/// asignacion: 219 de 274 vertices (80 %). La distancia entre las dos cifras
/// permite avisar sin falsos positivos. Contar solo `Mountain`/`Valley`: borde,
/// auxiliar y corte no son pliegues que cierre Maekawa.
pub fn mv_assignment_diagnosis(cp: &CreasePattern) -> MvDiagnosis {
    let mut montanas = vec![0usize; cp.vertices.len()];
    let mut valles = vec![0usize; cp.vertices.len()];
    for c in &cp.creases {
        let cuenta = match c.assignment {
            CreaseAssignment::Mountain => &mut montanas,
            CreaseAssignment::Valley => &mut valles,
            _ => continue,
        };
        cuenta[c.v0] += 1;
        cuenta[c.v1] += 1;
    }
    let mut d = MvDiagnosis { even_evaluated: 0, maekawa_violations: 0, odd_vertices: Vec::new() };
    for v in cp.interior_vertices() {
        let (m, va) = (montanas[v], valles[v]);
        let grado = m + va;
        if grado == 0 {
            continue;
        }
        if grado % 2 == 1 {
            let p = cp.vertices[v].position;
            d.odd_vertices.push((p.x, p.y));
        } else {
            d.even_evaluated += 1;
            if m.abs_diff(va) != 2 {
                d.maekawa_violations += 1;
            }
        }
    }
    d
}

/// Un segmento ya clasificado: sus extremos en pixeles y su asignacion.
type ColoredSeg = ((f64, f64), (f64, f64), CreaseAssignment);

/// Radio, en pixeles, alrededor de un pliegue importado dentro del cual un
/// pixel de tinta queda EXPLICADO: medio grosor de trazo mas el antialiasing.
const COVERAGE_RADIUS_PX: f64 = 3.0;

/// Por debajo de esta cobertura el patron NO se reconoce y el import falla con
/// un error claro, en vez de abrir un patron a medias. Medido: el GenericMan16
/// con la rejilla mal deducida explicaba el 26,3 % de su tinta; el Bookman, al
/// que le faltan 6 lineas fuera de la rejilla, el 96,6 %. El corte va holgado
/// entre los dos.
const RECOGNIZED_MIN: f64 = 0.90;

/// Desde esta cobertura el patron se da por entendido entero y no se avisa. Entre
/// [`RECOGNIZED_MIN`] y esto, abre con un aviso de lo que no entro.
const FULLY_RECOGNIZED: f64 = 0.99;

/// Por debajo de esta precision lo importado NO es el dibujo: es una
/// aproximacion (escaleras sobre lineas que no siguen la rejilla). Medido: los
/// patrones reales bien leidos dan un 100,0 % exacto; lineas a 22,5 grados
/// escalonadas, un 94,1 % aun siendo gruesas (3 px, el peor caso: con lineas
/// finas los escalones se salen mucho mas).
const PRECISE_MIN: f64 = 0.98;

/// Radio, en pixeles, dentro del cual un punto de un pliegue importado cuenta
/// como SOBRE su tinta: el error de posicion de la rejilla ([`FIT_TOLERANCE_PX`])
/// mas medio grosor de trazo.
const PRECISION_RADIUS_PX: i64 = 2;

/// ¿Que fraccion de la LONGITUD de los pliegues importados cae sobre tinta de
/// su color? Es la medida simetrica de [`ink_coverage`], y hace falta porque la
/// cobertura sola se deja enganar: con una rejilla fina, una ESCALERA de
/// aristas cortas cubre una linea inclinada gruesa sin ser esa linea (medido:
/// lineas a 22,5 grados, 1352 pliegues escalonados, 98,9 % de cobertura). Una
/// escalera tiene tramos que se salen de la linea; un patron bien leido, no.
fn crease_precision(image: &Image, segments: &[ColoredSeg]) -> f64 {
    let (w, h) = (image.width as i64, image.height as i64);
    let r = PRECISION_RADIUS_PX;
    let (mut total, mut sobre) = (0usize, 0usize);
    for &(a, b, kind) in segments {
        let es_suya: fn(u8, u8, u8) -> bool = match kind {
            CreaseAssignment::Mountain => is_red,
            CreaseAssignment::Valley => is_blue,
            _ => continue,
        };
        let largo = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let pasos = largo.ceil().max(1.0) as usize;
        for k in 0..=pasos {
            let t = k as f64 / pasos as f64;
            let (cx, cy) =
                ((a.0 + (b.0 - a.0) * t).round() as i64, (a.1 + (b.1 - a.1) * t).round() as i64);
            total += 1;
            let mut hay = false;
            'vecinos: for dy in -r..=r {
                for dx in -r..=r {
                    let (x, y) = (cx + dx, cy + dy);
                    if x >= 0 && y >= 0 && x < w && y < h {
                        let (rr, g, bb, _) = image.pixel(x as usize, y as usize);
                        if es_suya(rr, g, bb) {
                            hay = true;
                            break 'vecinos;
                        }
                    }
                }
            }
            sobre += usize::from(hay);
        }
    }
    if total == 0 {
        return 1.0;
    }
    sobre as f64 / total as f64
}

/// ¿Que fraccion de la tinta del dibujo explican los pliegues importados?
///
/// El importador no sabia si habia fallado: el GenericMan16 con la rejilla mal
/// deducida «importaba» 310 pliegues sin un aviso, y eran solo las
/// horizontales. Esta es la comprobacion que faltaba, y es directa: se pintan
/// los pliegues importados, engordados [`COVERAGE_RADIUS_PX`], y se cuenta que
/// parte de los pixeles rojos del dibujo cae sobre una montana importada y que
/// parte de los azules sobre un valle. Un dibujo entendido queda casi entero
/// explicado; lo que el importador no sabe leer (lineas fuera de la rejilla, a
/// 22,5 grados, curvas) queda FUERA y se nota.
fn ink_coverage(image: &Image, segments: &[ColoredSeg]) -> f64 {
    let (w, h) = (image.width, image.height);
    let mut montana = vec![false; w * h];
    let mut valle = vec![false; w * h];
    let r = COVERAGE_RADIUS_PX;
    let ri = r.ceil() as i64;
    for &(a, b, kind) in segments {
        let mascara = match kind {
            CreaseAssignment::Mountain => &mut montana,
            CreaseAssignment::Valley => &mut valle,
            _ => continue,
        };
        let largo = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let pasos = (largo * 2.0).ceil().max(1.0) as usize;
        for k in 0..=pasos {
            let t = k as f64 / pasos as f64;
            let (cx, cy) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            for dy in -ri..=ri {
                for dx in -ri..=ri {
                    if ((dx * dx + dy * dy) as f64) > r * r {
                        continue;
                    }
                    let (x, y) = (cx.round() as i64 + dx, cy.round() as i64 + dy);
                    if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                        mascara[y as usize * w + x as usize] = true;
                    }
                }
            }
        }
    }
    let (mut tinta, mut explicada) = (0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            let (rr, g, b, _) = image.pixel(x, y);
            let i = y * w + x;
            if is_red(rr, g, b) {
                tinta += 1;
                explicada += usize::from(montana[i]);
            } else if is_blue(rr, g, b) {
                tinta += 1;
                explicada += usize::from(valle[i]);
            }
        }
    }
    if tinta == 0 {
        return 1.0;
    }
    explicada as f64 / tinta as f64
}

/// Hasta cuantas celdas, en cada eje, mide un tramo OBLICUO entre nudos. Con 3
/// entran las pendientes 1:2, 2:1, 1:3, 3:1 (las del Bookman), mas 2:3 y 3:2, y
/// salen las que ya no son «pequenas». No es arbitrario: cada cota mas anade
/// candidatos O(cota^2) por nudo y, sobre todo, mas ocasiones de que una linea
/// real casi paralela a un candidato (un 45 grados, un 1:2 vecino) lo apoye por
/// casualidad. Medido contra el GenericMan16, que no debe cambiar.
const MAX_OBLIQUE_CELLS: i64 = 3;

/// Un tramo oblicuo exige que casi TODAS sus muestras tengan tinta de su color.
/// Mas que las rectas ([`EDGE_AGREEMENT`]): una recta cae sobre la rejilla y
/// una oblicua cruza lineas ajenas en un angulo bajo, y con el 60 % bastaria
/// una linea vecina casi paralela para inventar un pliegue.
const OBLIQUE_AGREEMENT: f64 = 0.9;

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// Muestras por arista. Veinte bastan para decidir por mayoria y mantienen el
/// coste bajo: un patron de 32x32 tiene unas 2.100 aristas rectas.
const SAMPLES_PER_EDGE: usize = 20;

/// Fraccion de muestras que deben coincidir para aceptar una arista. Por debajo
/// se descarta: mejor un pliegue de menos que uno inventado con cuatro pixeles.
const EDGE_AGREEMENT: f64 = 0.6;

/// Paso minimo en pixeles por debajo del cual la lectura deja de ser fiable.
const MIN_RELIABLE_PITCH: f64 = 8.0;

/// Decodifica un PNG a RGBA de 8 bits, sea cual sea su tipo de color: las
/// transformaciones expanden paleta y escala de grises, y normalizan a 8 bits.
pub fn decode_png(bytes: &[u8]) -> Result<Image, RasterError> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    let mut reader = decoder.read_info().map_err(|e| RasterError::Png(e.to_string()))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| RasterError::Png("tamano de buffer desconocido".to_string()))?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf).map_err(|e| RasterError::Png(e.to_string()))?;
    let (w, h) = (info.width as usize, info.height as usize);
    let channels = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        other => return Err(RasterError::Png(format!("tipo de color no soportado: {other:?}"))),
    };
    let mut rgba = vec![255u8; w * h * 4];
    for i in 0..w * h {
        rgba[i * 4] = buf[i * channels];
        rgba[i * 4 + 1] = buf[i * channels + 1];
        rgba[i * 4 + 2] = buf[i * channels + 2];
    }
    Ok(Image { width: w, height: h, rgba })
}

/// Lo que decide que es CONTORNO: el fondo de la imagen.
///
/// El contorno se buscaba como «lo oscuro», que en un papel blanco es la linea
/// del borde. Con FONDO OSCURO —el Bookman de la comunidad: (37,37,37) en el
/// 82,6 % de los pixeles, contorno gris claro (176,176,176)— lo oscuro es el
/// fondo entero: medido, 1753 de sus 1771 pliegues salian como borde, y como
/// el «papel» era la imagen entera, la rejilla quedaba descuadrada. El contorno
/// es lo que CONTRASTA con el fondo, sea este claro u oscuro.
struct Paleta {
    fondo_claro: bool,
    luma_fondo: f64,
}

impl Paleta {
    fn de_fondo(fondo: (u8, u8, u8)) -> Self {
        let luma_fondo = luma(fondo.0, fondo.1, fondo.2);
        Paleta { fondo_claro: luma_fondo >= 128.0, luma_fondo }
    }

    /// El fondo es el color DOMINANTE: en un patron, lo que no es linea.
    fn de_imagen(image: &Image) -> Self {
        let mut cuenta: std::collections::HashMap<(u8, u8, u8), usize> =
            std::collections::HashMap::new();
        for y in 0..image.height {
            for x in 0..image.width {
                let (r, g, b, _) = image.pixel(x, y);
                *cuenta.entry((r, g, b)).or_default() += 1;
            }
        }
        let fondo = cuenta.into_iter().max_by_key(|(_, n)| *n).map_or((255, 255, 255), |(c, _)| c);
        Self::de_fondo(fondo)
    }

    /// ¿Es CONTORNO? Con fondo claro, la regla de siempre: los tres canales
    /// por debajo de 90. Con fondo oscuro, un gris (sin color) que se levanta
    /// sobre el fondo por mas de [`BORDER_CONTRAST`]: el contorno de un papel
    /// oscuro es claro, y la rejilla tenue (54,54,54 en el Bookman) no llega.
    fn es_contorno(&self, r: u8, g: u8, b: u8) -> bool {
        if self.fondo_claro {
            return r < 90 && g < 90 && b < 90;
        }
        let gris = r.max(g).max(b) - r.min(g).min(b) < 40;
        gris && luma(r, g, b) > self.luma_fondo + BORDER_CONTRAST
    }
}

/// Cuanto tiene que destacar el contorno sobre un fondo OSCURO.
const BORDER_CONTRAST: f64 = 100.0;

fn luma(r: u8, g: u8, b: u8) -> f64 {
    0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b)
}

/// Que pliegue representa un pixel, si representa alguno.
fn classify(r: u8, g: u8, b: u8, paleta: &Paleta) -> Option<CreaseAssignment> {
    if is_red(r, g, b) {
        return Some(CreaseAssignment::Mountain);
    }
    if is_blue(r, g, b) {
        return Some(CreaseAssignment::Valley);
    }
    if paleta.es_contorno(r, g, b) {
        return Some(CreaseAssignment::Border);
    }
    None
}

/// La caja del papel: todo lo que sea tinta reconocible.
fn paper_bbox(image: &Image, paleta: &Paleta) -> Option<(usize, usize, usize, usize)> {
    let (mut minx, mut maxx, mut miny, mut maxy) = (usize::MAX, 0usize, usize::MAX, 0usize);
    let mut seen = false;
    for y in 0..image.height {
        for x in 0..image.width {
            let (r, g, b, _) = image.pixel(x, y);
            if classify(r, g, b, paleta).is_some() {
                minx = minx.min(x);
                maxx = maxx.max(x);
                miny = miny.min(y);
                maxy = maxy.max(y);
                seen = true;
            }
        }
    }
    seen.then_some((minx, maxx, miny, maxy))
}

/// Clasifica una arista muestreando a lo largo de su EJE.
///
/// Mira un entorno de 3x3 en cada muestra porque las lineas finas llevan
/// antialiasing: el centro exacto puede caer en un pixel mezcla mientras el
/// color vivo esta justo al lado. Y montana o valle mandan sobre borde, porque
/// una linea de color que roza el contorno sigue siendo un pliegue.
fn sample_edge(
    image: &Image,
    paleta: &Paleta,
    a: (f64, f64),
    b: (f64, f64),
    agreement: f64,
) -> Option<CreaseAssignment> {
    sample_edge_n(image, paleta, a, b, agreement, SAMPLES_PER_EDGE)
}

/// [`sample_edge`] con un numero de muestras propio: las mitades de una
/// diagonal llevan la mitad, para que la densidad (una muestra cada ~1,4 px
/// en el hutao) y la fraccion exigida sean las mismas que las de la entera.
fn sample_edge_n(
    image: &Image,
    paleta: &Paleta,
    a: (f64, f64),
    b: (f64, f64),
    agreement: f64,
    samples: usize,
) -> Option<CreaseAssignment> {
    let mut votes = [0usize; 3];
    for k in 0..samples {
        let t = (k as f64 + 0.5) / samples as f64;
        let px = a.0 + (b.0 - a.0) * t;
        let py = a.1 + (b.1 - a.1) * t;
        let mut best: Option<CreaseAssignment> = None;
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let x = px.round() as i32 + dx;
                let y = py.round() as i32 + dy;
                if x < 0 || y < 0 || x as usize >= image.width || y as usize >= image.height {
                    continue;
                }
                let (r, g, bb, _) = image.pixel(x as usize, y as usize);
                if let Some(c) = classify(r, g, bb, paleta) {
                    if best.is_none() || matches!(best, Some(CreaseAssignment::Border)) {
                        best = Some(c);
                    }
                }
            }
        }
        match best {
            Some(CreaseAssignment::Mountain) => votes[0] += 1,
            Some(CreaseAssignment::Valley) => votes[1] += 1,
            Some(CreaseAssignment::Border) => votes[2] += 1,
            _ => {}
        }
    }
    let needed = (samples as f64 * agreement).ceil() as usize;
    let (i, &n) = votes.iter().enumerate().max_by_key(|(_, &n)| n)?;
    if n < needed {
        return None;
    }
    Some(match i {
        0 => CreaseAssignment::Mountain,
        1 => CreaseAssignment::Valley,
        _ => CreaseAssignment::Border,
    })
}

/// Importa un PNG de patron en rejilla. Ver los limites del modulo.
pub fn parse_png(bytes: &[u8]) -> Result<RasterOutcome, RasterError> {
    parse_image(&decode_png(bytes)?)
}

/// [`parse_png`] de una imagen ya decodificada, como la que lleva dentro un PDF.
pub fn parse_image(image: &Image) -> Result<RasterOutcome, RasterError> {
    let paleta = Paleta::de_imagen(image);
    let (minx, maxx, miny, maxy) = paper_bbox(image, &paleta).ok_or(RasterError::Empty)?;
    let lattice = detect_lattice(image).ok_or(RasterError::NoLattice)?;
    let mut notes: Vec<RasterNote> = Vec::new();

    let ancho = (maxx - minx) as f64;
    let alto = (maxy - miny) as f64;
    // Las divisiones se REDONDEAN y el paso se recalcula del papel: el paso
    // medido arrastra el error de la deteccion (0,7 % en el patron real), y
    // acumularlo desplazaria las aristas mas lejanas al origen hasta caer fuera
    // de su linea.
    let (px, py) = ink_peaks(image);
    let ajuste = fit_divisions(&px, &py, (minx as f64, ancho), (miny as f64, alto));
    let (divs_x, divs_y) = ajuste.unwrap_or((
        (ancho / lattice.pitch_x).round().max(1.0),
        (alto / lattice.pitch_y).round().max(1.0),
    ));
    let step_x = ancho / divs_x;
    let step_y = alto / divs_y;
    let too_fine = step_x < MIN_RELIABLE_PITCH || step_y < MIN_RELIABLE_PITCH;
    if too_fine {
        notes.push(RasterNote::PitchTooFine { pitch: step_x.min(step_y) });
    }

    // Con la rejilla AJUSTADA las celdas son cuadradas por construccion
    // (`fit_divisions` exige que el alto sea un numero entero de pasos), asi que
    // la geometria emitida usa UN solo paso exacto: el del eje x. Sin ajuste se
    // conserva el paso de cada eje, como siempre.
    let exact_step = (step_x, if ajuste.is_some() { step_x } else { step_y });
    let at_x = |i: f64| minx as f64 + i * step_x;
    let at_y = |j: f64| miny as f64 + j * step_y;
    let mut segments: Vec<ColoredSeg> = Vec::new();

    for i in 0..=divs_x as usize {
        for j in 0..divs_y as usize {
            let a = (at_x(i as f64), at_y(j as f64));
            let b = (at_x(i as f64), at_y(j as f64 + 1.0));
            if let Some(kind) = sample_edge(image, &paleta, a, b, EDGE_AGREEMENT) {
                segments.push((a, b, kind));
            }
        }
    }
    for j in 0..=divs_y as usize {
        for i in 0..divs_x as usize {
            let a = (at_x(i as f64), at_y(j as f64));
            let b = (at_x(i as f64 + 1.0), at_y(j as f64));
            if let Some(kind) = sample_edge(image, &paleta, a, b, EDGE_AGREEMENT) {
                segments.push((a, b, kind));
            }
        }
    }

    // Las DOS diagonales de cada celda. Un patron de caja las usa a manos
    // llenas y sin ellas lo que entra no es el patron, es su esqueleto
    // ortogonal. Se muestrean igual que las rectas: por el eje, no por sus
    // extremos, que es justo donde cruzan las lineas ortogonales y donde un
    // criterio ingenuo veria color que no es suyo.
    for j in 0..divs_y as usize {
        for i in 0..divs_x as usize {
            let (x0, x1) = (at_x(i as f64), at_x(i as f64 + 1.0));
            let (y0, y1) = (at_y(j as f64), at_y(j as f64 + 1.0));
            for (a, b) in [((x0, y0), (x1, y1)), ((x1, y0), (x0, y1))] {
                // Una diagonal puede llevar DOS colores: montana hasta el centro
                // de la celda y valle desde el (el hutao real tiene cuatro asi;
                // el centro es un vertice de grado 4 con 3 valles y 1 montana,
                // que cumple Maekawa). Entera da 11 muestras de un color y 9
                // del otro, no llega a las 12 exigidas y se perdia, dejando
                // nudos de tres pliegues sin par colineal. Si las dos MITADES
                // se leen y difieren, se importan las dos mitades; si no, la
                // diagonal entera como siempre. Bajar el 60 % para que ganase
                // el color con 11 la habria leido ENTERA de un solo color, con
                // la mitad equivocada: no habria bloqueo pero si un Maekawa roto.
                let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                let half = SAMPLES_PER_EDGE / 2;
                let k1 = sample_edge_n(image, &paleta, a, mid, EDGE_AGREEMENT, half);
                let k2 = sample_edge_n(image, &paleta, mid, b, EDGE_AGREEMENT, half);
                match (k1, k2) {
                    (Some(k1), Some(k2)) if k1 != k2 => {
                        segments.push((a, mid, k1));
                        segments.push((mid, b, k2));
                    }
                    _ => {
                        if let Some(kind) = sample_edge(image, &paleta, a, b, EDGE_AGREEMENT) {
                            segments.push((a, b, kind));
                        }
                    }
                }
            }
        }
    }

    // Las PENDIENTES RACIONALES PEQUENAS entre nudos de la rejilla: del nudo
    // (i, j) al (i + p, j + q) con p y q primos entre si y a lo sumo
    // `MAX_OBLIQUE_CELLS`. El Bookman las usa en las esquinas inferiores (1:2,
    // 1:3, 2:1) y sin ellas le quedan nudos de grado 2 que no se pliegan.
    //
    // Solo vectores PRIMITIVOS: el (2, 4) pasa por el nudo (1, 2) y se lee como
    // dos (1, 2), de modo que nunca se solapan dos candidatos, y los pliegues
    // quedan partidos en los nudos donde se cruzan con otros (lo que la
    // planarizacion exige). Se excluyen las rectas y las diagonales de celda,
    // que ya se leyeron arriba.
    let (nx, ny) = (divs_x as i64, divs_y as i64);
    let max = MAX_OBLIQUE_CELLS;
    for p in -max..=max {
        for q in 1..=max {
            if gcd(p.abs(), q) != 1 || p == 0 || p.abs() == q {
                continue;
            }
            for j in 0..=ny - q {
                for i in (-p).max(0)..=(nx - p).min(nx) {
                    let a = (at_x(i as f64), at_y(j as f64));
                    let b = (at_x((i + p) as f64), at_y((j + q) as f64));
                    if let Some(kind) = sample_edge(image, &paleta, a, b, OBLIQUE_AGREEMENT) {
                        segments.push((a, b, kind));
                    }
                }
            }
        }
    }

    if segments.is_empty() {
        return Err(RasterError::Empty);
    }
    let coverage = ink_coverage(image, &segments);
    let precision = crease_precision(image, &segments);
    if coverage < RECOGNIZED_MIN || precision < PRECISE_MIN {
        return Err(RasterError::NotRecognized { coverage, precision });
    }
    if coverage < FULLY_RECOGNIZED {
        notes.push(RasterNote::PartlyRecognized { coverage });
    }
    if !segments
        .iter()
        .any(|(_, _, k)| matches!(k, CreaseAssignment::Mountain | CreaseAssignment::Valley))
    {
        notes.push(RasterNote::NoFolds);
    }

    // (El aviso de los vertices de grado 2 se anade tras construir el patron.)
    // Vertices unicos por posicion cuantizada, y el eje `y` INVERTIDO: en una
    // imagen crece hacia abajo y en el documento hacia arriba.
    let mut index: std::collections::HashMap<(i64, i64), usize> = std::collections::HashMap::new();
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut creases: Vec<Crease> = Vec::new();
    let quantize = |v: f64| (v / 1e-6).round() as i64;
    // Del pixel a la geometria EXACTA: todo extremo es un nudo de la rejilla o
    // el centro de una celda (donde se parten las diagonales de dos colores), o
    // sea un multiplo de MEDIO paso. Se redondea a ese multiplo y se emite como
    // `origen + indice * paso`: con la misma expresion para el mismo punto, la
    // planarizacion (que cuantiza a 1e-12) los une sin holguras, y la
    // imprecision del pixel (celdas de 24,34 x 24,36 px) no llega al patron.
    let exacto = |p: (f64, f64)| {
        let medio = |v: f64, origen: f64, paso: f64, n: f64| {
            let k = ((v - origen) / paso * 2.0).round().clamp(0.0, 2.0 * n);
            origen + k / 2.0 * paso
        };
        (
            medio(p.0, minx as f64, exact_step.0, divs_x),
            medio(p.1, miny as f64, exact_step.1, divs_y),
        )
    };
    for (a, b, assignment) in segments {
        let (a, b) = if ajuste.is_some() { (exacto(a), exacto(b)) } else { (a, b) };
        let mut id_of = |p: (f64, f64)| {
            *index.entry((quantize(p.0), quantize(-p.1))).or_insert_with(|| {
                vertices.push(Vertex {
                    position: nalgebra::Point2::new(p.0, -p.1),
                    is_boundary: false,
                });
                vertices.len() - 1
            })
        };
        let (v0, v1) = (id_of(a), id_of(b));
        creases.push(Crease { v0, v1, assignment, target_fold_angle: 0.0 });
    }
    for c in &creases {
        if matches!(c.assignment, CreaseAssignment::Border) {
            vertices[c.v0].is_boundary = true;
            vertices[c.v1].is_boundary = true;
        }
    }

    let cp = CreasePattern { vertices, creases, faces: Vec::new() };
    // Casi cualquier dibujo cabe en una rejilla de celdas de unos pocos pixeles. Si ademas quedan
    // pliegues que mueren en el papel, la rejilla es inventada y lo leido no es el patron.
    if too_fine && has_loose_ends(&cp) {
        return Err(RasterError::NoLattice);
    }
    let atascados = angled_degree_two(&cp);
    if !atascados.is_empty() {
        notes.push(RasterNote::AngledDegreeTwo { positions: atascados });
    }

    Ok(RasterOutcome { cp, notes, coverage })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una imagen blanca con rectas verticales de tinta cada `paso` pixeles.
    fn lineas_verticales(lado: usize, paso: usize, grosor: usize) -> Image {
        let mut rgba = vec![255u8; lado * lado * 4];
        for y in 0..lado {
            for x in 0..lado {
                if x % paso < grosor {
                    let i = (y * lado + x) * 4;
                    rgba[i] = 217; // el rojo de la leyenda de ORIPA
                    rgba[i + 1] = 64;
                    rgba[i + 2] = 51;
                }
            }
        }
        Image { width: lado, height: lado, rgba }
    }

    /// Codifica un RGBA como PNG en memoria, para probar `parse_png` con bytes
    /// de verdad y no con una estructura ya decodificada.
    fn a_png(w: usize, h: usize, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().expect("cabecera");
            w.write_image_data(rgba).expect("datos");
        }
        out
    }

    /// Un patron sintetico: papel de 10..90 con contorno negro y tres pliegues
    /// verticales rojos en x = 30, 50 y 70 (paso 20, o sea 4 divisiones).
    fn patron_sintetico() -> Vec<u8> {
        let lado = 100usize;
        let mut rgba = vec![255u8; lado * lado * 4];
        let mut set = |x: usize, y: usize, c: (u8, u8, u8)| {
            let i = (y * lado + x) * 4;
            rgba[i] = c.0;
            rgba[i + 1] = c.1;
            rgba[i + 2] = c.2;
        };
        let negro = (20u8, 20u8, 20u8);
        let rojo = (217u8, 64u8, 51u8);
        for t in 10..=90 {
            set(t, 10, negro);
            set(t, 90, negro);
            set(10, t, negro);
            set(90, t, negro);
        }
        for x in [30usize, 50, 70] {
            for y in 10..=90 {
                set(x, y, rojo);
            }
        }
        a_png(lado, lado, &rgba)
    }

    /// GARANTIZA que las DIAGONALES a 45 grados se leen. Un patron de caja las
    /// usa a manos llenas —en el patron real se ven a simple vista— y sin ellas
    /// lo que entra no es el patron, es su esqueleto ortogonal.
    #[test]
    fn las_diagonales_a_45_grados_tambien_entran() {
        let lado = 100usize;
        let mut rgba = vec![255u8; lado * lado * 4];
        let mut set = |x: usize, y: usize, c: (u8, u8, u8)| {
            let i = (y * lado + x) * 4;
            rgba[i] = c.0;
            rgba[i + 1] = c.1;
            rgba[i + 2] = c.2;
        };
        let negro = (20u8, 20u8, 20u8);
        let rojo = (217u8, 64u8, 51u8);
        let azul = (51u8, 115u8, 230u8);
        for t in 10..=90 {
            set(t, 10, negro);
            set(t, 90, negro);
            set(10, t, negro);
            set(90, t, negro);
        }
        // Tres verticales rojas fijan el paso de la rejilla en 20 px.
        for x in [30usize, 50, 70] {
            for y in 10..=90 {
                set(x, y, rojo);
            }
        }
        // Y una diagonal azul que cruza la celda de (10,10) a (30,30).
        for t in 0..=20 {
            set(10 + t, 10 + t, azul);
        }

        let out = parse_png(&a_png(lado, lado, &rgba)).expect("importa");
        let diagonal = out.cp.creases.iter().any(|c| {
            let (a, b) = (out.cp.vertices[c.v0].position, out.cp.vertices[c.v1].position);
            c.assignment == engine::cp::CreaseAssignment::Valley
                && (a.x - b.x).abs() > 1.0
                && (a.y - b.y).abs() > 1.0
        });
        assert!(diagonal, "la diagonal azul de la celda esquina debe entrar como valle");
    }

    /// GARANTIZA que un PNG de patron entra como `CreasePattern`: el contorno
    /// oscuro es el papel y cada pliegue se lee por el COLOR de sus pixeles a
    /// lo largo de la arista, no por comparar pixeles sueltos.
    #[test]
    fn un_png_de_patron_entra_con_sus_pliegues() {
        let out = parse_png(&patron_sintetico()).expect("el PNG de patron importa");
        let montanas: Vec<f64> = out
            .cp
            .creases
            .iter()
            .filter(|c| c.assignment == engine::cp::CreaseAssignment::Mountain)
            .map(|c| out.cp.vertices[c.v0].position.x)
            .collect();
        for x in [30.0, 50.0, 70.0] {
            assert!(
                montanas.iter().any(|m| (m - x).abs() < 1.5),
                "falta el pliegue vertical en x={x}: {montanas:?}"
            );
        }
        let bordes = out
            .cp
            .creases
            .iter()
            .filter(|c| c.assignment == engine::cp::CreaseAssignment::Border)
            .count();
        assert!(bordes >= 4, "el contorno del papel entra como borde: {bordes}");
    }

    /// GARANTIZA que el AZUL de Material Design (#2196F3 = 33,150,243), uno de
    /// los azules mas usados en los patrones de la comunidad, es VALLE. La regla
    /// exigia verde < 150 y este tiene 150 justo: se quedaba fuera por un punto.
    #[test]
    fn el_azul_de_material_es_valle() {
        let paleta = Paleta::de_fondo((255, 255, 255));
        assert_eq!(classify(33, 150, 243, &paleta), Some(CreaseAssignment::Valley));
        assert_eq!(classify(229, 115, 115, &paleta), Some(CreaseAssignment::Mountain));
    }

    /// Un patron sintetico con FONDO OSCURO, como el Bookman de la comunidad:
    /// fondo (37,37,37), contorno GRIS CLARO de 10 a 90, rejilla gris oscura
    /// cada 20 px, montanas rojas en x = 30 y 70 y un valle azul Material en
    /// x = 50.
    fn patron_fondo_oscuro() -> Vec<u8> {
        let lado = 100usize;
        let mut rgba = Vec::with_capacity(lado * lado * 4);
        for _ in 0..lado * lado {
            rgba.extend_from_slice(&[37, 37, 37, 255]);
        }
        let mut set = |x: usize, y: usize, c: (u8, u8, u8)| {
            let i = (y * lado + x) * 4;
            rgba[i] = c.0;
            rgba[i + 1] = c.1;
            rgba[i + 2] = c.2;
        };
        let rejilla = (54u8, 54u8, 54u8);
        for k in [30usize, 50, 70] {
            for t in 10..=90 {
                set(k, t, rejilla);
                set(t, k, rejilla);
            }
        }
        let gris = (176u8, 176u8, 176u8);
        for t in 10..=90 {
            set(t, 10, gris);
            set(t, 90, gris);
            set(10, t, gris);
            set(90, t, gris);
        }
        let rojo = (229u8, 115u8, 115u8);
        let azul = (33u8, 150u8, 243u8);
        for y in 10..=90 {
            set(30, y, rojo);
            set(70, y, rojo);
            set(50, y, azul);
        }
        a_png(lado, lado, &rgba)
    }

    /// GARANTIZA que un patron con FONDO OSCURO entra bien. El contorno se
    /// buscaba como «lo oscuro», que en un papel blanco es la linea del borde y
    /// aqui es el FONDO entero: medido con el Bookman real, 1753 de 1771
    /// pliegues salian como borde. Ahora el borde es lo que CONTRASTA con el
    /// fondo, sea cual sea.
    #[test]
    fn un_png_con_fondo_oscuro_entra_con_su_contorno_y_sus_pliegues() {
        let out = parse_png(&patron_fondo_oscuro()).expect("el PNG de fondo oscuro importa");
        let cp = &out.cp;
        let x_de = |k: CreaseAssignment| -> Vec<f64> {
            cp.creases
                .iter()
                .filter(|c| c.assignment == k)
                .map(|c| cp.vertices[c.v0].position.x)
                .collect()
        };
        let montanas = x_de(CreaseAssignment::Mountain);
        for x in [30.0, 70.0] {
            assert!(montanas.iter().any(|m| (m - x).abs() < 1.5), "falta la montana en x={x}");
        }
        let valles = x_de(CreaseAssignment::Valley);
        assert!(valles.iter().any(|v| (v - 50.0).abs() < 1.5), "falta el valle azul en x=50");

        // Los bordes, SOLO en el contorno: ni uno dentro del papel.
        let bordes: Vec<_> =
            cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Border).collect();
        assert!(bordes.len() >= 4, "el contorno gris entra como borde: {}", bordes.len());
        for c in bordes {
            let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
            let en_contorno = |p: nalgebra::Point2<f64>| {
                (p.x - 10.0).abs() < 1.5
                    || (p.x - 90.0).abs() < 1.5
                    || (p.y + 10.0).abs() < 1.5
                    || (p.y + 90.0).abs() < 1.5
            };
            assert!(en_contorno(a) && en_contorno(b), "borde DENTRO del papel: {a:?}-{b:?}");
        }
    }

    /// Lienzo blanco de `lado` con contorno negro de `a` a `b` (inclusive).
    fn lienzo_con_contorno(lado: usize, a: usize, b: usize) -> Vec<u8> {
        let mut rgba = vec![255u8; lado * lado * 4];
        for t in a..=b {
            for (x, y) in [(t, a), (t, b), (a, t), (b, t)] {
                let i = (y * lado + x) * 4;
                rgba[i..i + 3].copy_from_slice(&[20, 20, 20]);
            }
        }
        rgba
    }

    fn pinta(rgba: &mut [u8], lado: usize, x: usize, y: usize, c: [u8; 3]) {
        let i = (y * lado + x) * 4;
        rgba[i..i + 3].copy_from_slice(&c);
    }

    /// Las `x` de los pliegues verticales importados de un tipo.
    fn verticales(out: &RasterOutcome, k: CreaseAssignment) -> Vec<f64> {
        out.cp
            .creases
            .iter()
            .filter(|c| c.assignment == k)
            .filter(|c| {
                let (a, b) = (out.cp.vertices[c.v0].position, out.cp.vertices[c.v1].position);
                (a.x - b.x).abs() < 1e-6
            })
            .map(|c| out.cp.vertices[c.v0].position.x)
            .collect()
    }

    /// GARANTIZA que un paso NO ENTERO no se acumula en error. Réplica del
    /// GenericMan16 de la comunidad: papel de 779 px y rejilla REAL de 32
    /// (paso 24,34), con las líneas largas en celdas PARES —lo que se ve es una
    /// rejilla de 16— y una a MEDIA celda de esa rejilla de 16. Antes el paso se
    /// estimaba en 25, 779/25 → 31 divisiones, y la deriva sacaba del sitio casi
    /// todas las verticales: medido en el patrón real, NI UNA vertical entraba.
    #[test]
    fn un_paso_no_entero_no_arrastra_las_verticales_fuera_de_su_sitio() {
        let (lado, a, b) = (800usize, 15usize, 794usize);
        let mut rgba = lienzo_con_contorno(lado, a, b);
        let paso = (b - a) as f64 / 32.0;
        let x_de = |k: usize| (a as f64 + k as f64 * paso).round() as usize;
        let rojo = [255, 0, 0];
        let azul = [0, 0, 255];
        for k in (2..32).step_by(2) {
            for y in a..=b {
                pinta(&mut rgba, lado, x_de(k), y, rojo);
            }
        }
        for y in a..=b {
            pinta(&mut rgba, lado, x_de(13), y, azul); // a media celda de la rejilla de 16
        }
        let out = parse_png(&a_png(lado, lado, &rgba)).expect("importa");
        let rojas = verticales(&out, CreaseAssignment::Mountain);
        for k in (2..32).step_by(2) {
            let x = x_de(k) as f64;
            assert!(rojas.iter().any(|r| (r - x).abs() < 1.5), "falta la vertical k={k} (x={x})");
        }
        let azules = verticales(&out, CreaseAssignment::Valley);
        let x13 = x_de(13) as f64;
        assert!(azules.iter().any(|v| (v - x13).abs() < 1.5), "falta la de media celda (x={x13})");
    }

    /// GARANTIZA celdas CUADRADAS: sin ellas la diagonal de una celda no va a
    /// 45° y no casa con ningún pliegue. Réplica del otro fallo del GenericMan:
    /// los picos verticales daban un paso y los horizontales el DOBLE, porque la
    /// horizontal a media celda es corta y no llega al umbral de tinta.
    #[test]
    fn las_celdas_son_cuadradas_aunque_un_eje_tenga_menos_lineas() {
        let (lado, a, b) = (340usize, 10usize, 330usize);
        let mut rgba = lienzo_con_contorno(lado, a, b);
        let rojo = [255, 0, 0];
        let azul = [0, 0, 255];
        // Verticales cada 20 px (16 divisiones), horizontales cada 40 (8).
        for k in 1..16 {
            for y in a..=b {
                pinta(&mut rgba, lado, a + 20 * k, y, rojo);
            }
        }
        for k in 1..8 {
            for x in a..=b {
                pinta(&mut rgba, lado, x, a + 40 * k, rojo);
            }
        }
        // Una diagonal a 45° en la celda (1,1) de 20×20: de (30,30) a (50,50).
        for t in 0..=20 {
            pinta(&mut rgba, lado, 30 + t, 30 + t, azul);
        }
        let out = parse_png(&a_png(lado, lado, &rgba)).expect("importa");
        let diagonal = out.cp.creases.iter().any(|c| {
            let (p, q) = (out.cp.vertices[c.v0].position, out.cp.vertices[c.v1].position);
            c.assignment == CreaseAssignment::Valley
                && ((p.x - 30.0).abs() < 1.5 && (p.y + 30.0).abs() < 1.5
                    || (q.x - 30.0).abs() < 1.5 && (q.y + 30.0).abs() < 1.5)
                && ((p.x - q.x).abs() - (p.y - q.y).abs()).abs() < 1.5
        });
        assert!(diagonal, "la diagonal de la celda (1,1) debe entrar como valle");
    }

    /// GARANTIZA que las coordenadas salen EXACTAS: un papel de 400 x 401 px con
    /// 8 divisiones (celdas de 50 x 50,125 px, NO cuadradas en el pixel) debe
    /// importarse con celdas CUADRADAS en coordenadas de papel, nudos en
    /// `origen + indice * paso` y un vertice de grado 4 (vertical + las dos
    /// diagonales de arriba) que cumple Kawasaki con residuo ~0. Con la
    /// geometria del pixel el residuo era ~1e-3 rad: imprecision del import, no
    /// del dibujo.
    #[test]
    fn la_rejilla_detectada_emite_coordenadas_exactas_con_celdas_cuadradas() {
        let (w, h, a) = (420usize, 421usize, 10usize);
        let (ancho, alto) = (400usize, 401usize);
        let mut rgba = vec![255u8; w * h * 4];
        let mut pon = |x: usize, y: usize, c: [u8; 3]| {
            let i = (y * w + x) * 4;
            rgba[i..i + 3].copy_from_slice(&c);
        };
        for t in 0..=ancho {
            pon(a + t, a, [20, 20, 20]);
            pon(a + t, a + alto, [20, 20, 20]);
        }
        for t in 0..=alto {
            pon(a, a + t, [20, 20, 20]);
            pon(a + ancho, a + t, [20, 20, 20]);
        }
        for k in 1..8 {
            for t in 0..=alto {
                pon(a + 50 * k, a + t, [255, 0, 0]);
            }
        }
        // Vertice (4, 4): la vertical ya pasa; las dos diagonales hacia arriba.
        let ny = |j: f64| a as f64 + j * alto as f64 / 8.0;
        let (cx, cy) = ((a + 200) as f64, ny(4.0));
        for (fx, fy) in [(250.0, ny(3.0)), (150.0, ny(3.0))] {
            let (ex, ey) = (fx + a as f64, fy);
            let n = 200;
            for s in 0..=n {
                let f = s as f64 / n as f64;
                let (x, y) = (cx + (ex - cx) * f, cy + (ey - cy) * f);
                for g in 0..2 {
                    pon(x.round() as usize + g, y.round() as usize, [0, 0, 255]);
                }
            }
        }
        let out = parse_png(&a_png(w, h, &rgba)).expect("importa");
        let paso = 50.0;
        for v in &out.cp.vertices {
            let i = (v.position.x - a as f64) / paso;
            let j = (-v.position.y - a as f64) / paso;
            assert!((i - i.round()).abs() < 1e-9, "x fuera del nudo: {}", v.position.x);
            assert!((j - j.round()).abs() < 1e-9, "y fuera del nudo: {}", v.position.y);
        }
        // Solo el vertice (4, 4): los otros extremos de las diagonales son nudos
        // de grado 3 que el propio dibujo sintetico deja sin cerrar.
        let centro = out
            .cp
            .vertices
            .iter()
            .position(|v| {
                (v.position.x - 210.0).abs() < 1e-9 && (v.position.y + 210.0).abs() < 1e-9
            })
            .expect("el vertice (4, 4)");
        let sectores = out.cp.fold_sector_angles(centro);
        assert_eq!(sectores.len(), 4, "vertical + dos diagonales = 4 pliegues");
        let residuo = (sectores[0] - sectores[1] + sectores[2] - sectores[3]).abs();
        assert!(residuo < 1e-9, "Kawasaki exacto, residuo {residuo}");
    }
    /// Un patron en rejilla (verticales rojas cada 20 px, 16 divisiones) mas
    /// una linea azul INCLINADA de pendiente `dy/dx` que empieza en (30, 30) y
    /// mide `largo` px en horizontal. La inclinada no es ni recta ni a 45°: el
    /// importador no la sabe leer.
    fn rejilla_con_inclinada(dx: usize, dy: usize, largo: usize) -> Vec<u8> {
        let (lado, a, b) = (340usize, 10usize, 330usize);
        let mut rgba = lienzo_con_contorno(lado, a, b);
        for k in 1..16 {
            for y in a..=b {
                pinta(&mut rgba, lado, a + 20 * k, y, [255, 0, 0]);
            }
        }
        for t in 0..=largo {
            let (x, y) = (30 + t, 30 + t * dy / dx);
            if y < b {
                pinta(&mut rgba, lado, x, y, [0, 0, 255]);
                pinta(&mut rgba, lado, x, y + 1, [0, 0, 255]);
            }
        }
        a_png(lado, lado, &rgba)
    }

    /// GARANTIZA que un dibujo que el importador NO entiende da un ERROR claro,
    /// no un patron a medias. Medido con el GenericMan16 y la rejilla mal
    /// deducida: 310 pliegues, sin un aviso, que explicaban el 26,3 % de su
    /// tinta. Aqui casi toda la tinta es una familia de lineas a 22,5° (metodo
    /// del arbol), que no siguen la rejilla.
    #[test]
    fn un_dibujo_que_no_se_entiende_es_un_error_claro() {
        let (lado, a, b) = (340usize, 10usize, 330usize);
        let mut rgba = lienzo_con_contorno(lado, a, b);
        for k in [4usize, 8, 12] {
            for y in a..=b {
                pinta(&mut rgba, lado, a + 20 * k, y, [255, 0, 0]);
            }
        }
        // Muchas lineas a 22,5° (tan = 0,414), gruesas: la mayor parte de la tinta.
        for c in 0..24 {
            for x in a..=b {
                let y = a as f64 + c as f64 * 12.0 + (x - a) as f64 * 0.414;
                for g in 0..3 {
                    let yy = y as usize + g;
                    if yy < b {
                        pinta(&mut rgba, lado, x, yy, [0, 0, 255]);
                    }
                }
            }
        }
        match parse_png(&a_png(lado, lado, &rgba)) {
            Err(RasterError::NotRecognized { coverage, precision }) => assert!(
                coverage < RECOGNIZED_MIN || precision < PRECISE_MIN,
                "cobertura {coverage}, precision {precision}"
            ),
            other => panic!("debia rechazarse con un error claro: {other:?}"),
        }
    }

    /// GARANTIZA que un patron entendido CASI entero abre, pero AVISA de lo que
    /// no entro: el Bookman real, medido, explicaba el 96,6 % de su tinta (le
    /// faltaban 6 lineas de pendiente 1:2 y 1:3, que ya se leen). Aqui la
    /// inclinada es 1:5, FUERA del limite de [`MAX_OBLIQUE_CELLS`]. Tirarlo
    /// entero seria peor.
    #[test]
    fn un_patron_casi_entero_abre_con_un_aviso() {
        let out = parse_png(&rejilla_con_inclinada(5, 1, 60)).expect("abre");
        assert!(
            out.coverage >= RECOGNIZED_MIN && out.coverage < FULLY_RECOGNIZED,
            "cobertura {}",
            out.coverage
        );
        assert!(
            out.notes.iter().any(|n| matches!(n, RasterNote::PartlyRecognized { .. })),
            "debe avisar de lo que no entro: {:?}",
            out.notes
        );
    }

    /// GARANTIZA que un patron entendido del todo abre SIN aviso.
    #[test]
    fn un_patron_entendido_del_todo_no_avisa() {
        let out = parse_png(&patron_fondo_oscuro()).expect("abre");
        assert!(out.coverage >= FULLY_RECOGNIZED, "cobertura {}", out.coverage);
        assert!(!out.notes.iter().any(|n| matches!(n, RasterNote::PartlyRecognized { .. })));
    }

    /// GARANTIZA el cimiento de todo el modulo: el PASO de la rejilla se deduce
    /// de la propia tinta, no se pide al usuario. Si esto falla, cada arista se
    /// muestrea en el sitio equivocado y el patron entero sale mal — asi que se
    /// prueba con una imagen sintetica cuyo paso conozco exactamente.
    #[test]
    fn el_paso_de_la_rejilla_se_deduce_de_la_tinta() {
        let img = lineas_verticales(200, 20, 3);
        let l = detect_lattice(&img).expect("una imagen con rectas periodicas tiene rejilla");
        assert!((l.pitch_x - 20.0).abs() < 0.5, "paso esperado ~20, detectado {}", l.pitch_x);
    }

    /// Color de un pliegue segun el fondo: el rojo y el azul de ORIPA sobre
    /// claro, los de Material (mas claros) sobre oscuro.
    fn tinta(oscuro: bool, k: CreaseAssignment) -> [u8; 3] {
        match (oscuro, k) {
            (false, CreaseAssignment::Mountain) => [255, 0, 0],
            (false, _) => [0, 0, 255],
            (true, CreaseAssignment::Mountain) => [229, 115, 115],
            (true, _) => [33, 150, 243],
        }
    }

    /// Lienzo de 340 px con el papel de 10 a 330, claro u oscuro, con contorno y
    /// la rejilla de 20 px (16 divisiones) FIJADA por verticales rojas, mas la
    /// rejilla tenue de un papel oscuro cuando toca. `vertical_corta` = (k, y)
    /// corta la vertical k a la altura y, para dejar un nudo con pocos pliegues.
    fn lienzo_de_rejilla(oscuro: bool, vertical_corta: Option<(usize, usize)>) -> Vec<u8> {
        let (lado, a, b) = (340usize, 10usize, 330usize);
        let mut rgba = if oscuro {
            let mut v = Vec::with_capacity(lado * lado * 4);
            for _ in 0..lado * lado {
                v.extend_from_slice(&[37, 37, 37, 255]);
            }
            for k in 1..16 {
                for t in a..=b {
                    pinta(&mut v, lado, a + 20 * k, t, [54, 54, 54]);
                    pinta(&mut v, lado, t, a + 20 * k, [54, 54, 54]);
                }
            }
            for t in a..=b {
                for (x, y) in [(t, a), (t, b), (a, t), (b, t)] {
                    pinta(&mut v, lado, x, y, [176, 176, 176]);
                }
            }
            v
        } else {
            lienzo_con_contorno(lado, a, b)
        };
        let rojo = tinta(oscuro, CreaseAssignment::Mountain);
        for k in 1..16 {
            let hasta = match vertical_corta {
                Some((kc, y)) if kc == k => y,
                _ => b,
            };
            for y in a..=hasta {
                pinta(&mut rgba, lado, a + 20 * k, y, rojo);
            }
        }
        rgba
    }

    /// Una recta de 2 px de grosor entre dos puntos de imagen.
    fn linea(rgba: &mut [u8], p: (usize, usize), q: (usize, usize), c: [u8; 3]) {
        let lado = 340usize;
        let n = p.0.abs_diff(q.0).max(p.1.abs_diff(q.1)).max(1);
        for t in 0..=n {
            let f = t as f64 / n as f64;
            let x = (p.0 as f64 + (q.0 as f64 - p.0 as f64) * f).round() as usize;
            let y = (p.1 as f64 + (q.1 as f64 - p.1 as f64) * f).round() as usize;
            pinta(rgba, lado, x, y, c);
            pinta(rgba, lado, x + 1, y, c);
        }
    }

    /// Una recta de `grosor` px (en perpendicular al eje mayor) entre dos puntos.
    fn linea_gruesa(
        rgba: &mut [u8],
        p: (usize, usize),
        q: (usize, usize),
        c: [u8; 3],
        grosor: usize,
    ) {
        let lado = 340usize;
        let n = p.0.abs_diff(q.0).max(p.1.abs_diff(q.1)).max(1);
        for t in 0..=n {
            let f = t as f64 / n as f64;
            let x = (p.0 as f64 + (q.0 as f64 - p.0 as f64) * f).round() as usize;
            let y = (p.1 as f64 + (q.1 as f64 - p.1 as f64) * f).round() as usize;
            for g in 0..grosor {
                pinta(rgba, lado, x + g, y, c);
            }
        }
    }

    /// ¿Hay un pliegue de `k` entre dos puntos (en pixeles de imagen; el patron
    /// lleva el eje `y` invertido)?
    fn hay_pliegue(out: &RasterOutcome, k: CreaseAssignment, p: (f64, f64), q: (f64, f64)) -> bool {
        let cerca = |v: nalgebra::Point2<f64>, t: (f64, f64)| {
            (v.x - t.0).abs() < 1.5 && (v.y + t.1).abs() < 1.5
        };
        out.cp.creases.iter().any(|c| {
            let (a, b) = (out.cp.vertices[c.v0].position, out.cp.vertices[c.v1].position);
            c.assignment == k && (cerca(a, p) && cerca(b, q) || cerca(a, q) && cerca(b, p))
        })
    }

    /// GARANTIZA que una diagonal de celda de DOS COLORES —montana hasta el
    /// centro, valle desde el— se lee en sus dos mitades. El hutao real tiene
    /// cuatro celdas asi (el centro es un vertice de grado 4, 3 valles y 1
    /// montana, que cumple Maekawa): la diagonal entera daba 11 muestras de un
    /// color y 9 del otro, no llegaba a las 12 necesarias y se perdia entera,
    /// dejando en cada extremo un nudo de tres pliegues sin par colineal, un
    /// vertice que no se puede plegar.
    #[test]
    fn una_diagonal_de_dos_colores_se_lee_por_mitades() {
        for grosor in [2usize, 4] {
            let mut rgba = lienzo_de_rejilla(false, None);
            let (rojo, azul) =
                (tinta(false, CreaseAssignment::Mountain), tinta(false, CreaseAssignment::Valley));
            // Celda de (50,50) a (70,70): la `/` azul entera y la `\` partida en
            // el centro (60,60), roja la primera mitad y azul la segunda.
            linea_gruesa(&mut rgba, (70, 50), (50, 70), azul, grosor);
            linea_gruesa(&mut rgba, (50, 50), (60, 60), rojo, grosor);
            linea_gruesa(&mut rgba, (60, 60), (70, 70), azul, grosor);
            let out = parse_png(&a_png(340, 340, &rgba)).expect("importa");
            assert!(
                hay_pliegue(&out, CreaseAssignment::Mountain, (50.0, 50.0), (60.0, 60.0)),
                "la mitad roja debe entrar como montana (grosor {grosor})"
            );
            assert!(
                hay_pliegue(&out, CreaseAssignment::Valley, (60.0, 60.0), (70.0, 70.0)),
                "la mitad azul debe entrar como valle (grosor {grosor})"
            );
            assert!(
                hay_pliegue(&out, CreaseAssignment::Valley, (70.0, 50.0), (50.0, 70.0)),
                "la diagonal azul entera debe seguir entrando (grosor {grosor})"
            );
        }
    }

    /// GARANTIZA que las dos diagonales de una celda, cruzadas en X, cada una
    /// de UN color, se siguen leyendo enteras: partir por mitades solo se hace
    /// cuando la diagonal tiene dos colores.
    #[test]
    fn dos_diagonales_cruzadas_de_un_color_siguen_enteras() {
        let mut rgba = lienzo_de_rejilla(false, None);
        linea_gruesa(&mut rgba, (50, 50), (70, 70), tinta(false, CreaseAssignment::Mountain), 3);
        linea_gruesa(&mut rgba, (70, 50), (50, 70), tinta(false, CreaseAssignment::Valley), 3);
        let out = parse_png(&a_png(340, 340, &rgba)).expect("importa");
        assert!(hay_pliegue(&out, CreaseAssignment::Mountain, (50.0, 50.0), (70.0, 70.0)));
        assert!(hay_pliegue(&out, CreaseAssignment::Valley, (70.0, 50.0), (50.0, 70.0)));
    }

    /// GARANTIZA que las pendientes racionales pequenas entre nudos entran, en
    /// fondo claro y oscuro: el Bookman real las usa (1:2, 1:3, 2:1) en las
    /// esquinas inferiores y sin ellas queda con vertices de grado 2 que no se
    /// pliegan.
    #[test]
    fn las_pendientes_1_a_2_y_1_a_3_entre_nudos_entran() {
        for oscuro in [false, true] {
            let mut rgba = lienzo_de_rejilla(oscuro, None);
            let azul = tinta(oscuro, CreaseAssignment::Valley);
            let roja = tinta(oscuro, CreaseAssignment::Mountain);
            linea(&mut rgba, (110, 110), (130, 150), azul); // 1:2
            linea(&mut rgba, (190, 110), (250, 130), roja); // 3:1
            linea(&mut rgba, (110, 210), (130, 270), azul); // 1:3
            linea(&mut rgba, (190, 210), (230, 230), roja); // 2:1
            let out = parse_png(&a_png(340, 340, &rgba)).expect("importa");
            let v = CreaseAssignment::Valley;
            let m = CreaseAssignment::Mountain;
            assert!(hay_pliegue(&out, v, (110.0, 110.0), (130.0, 150.0)), "1:2 (oscuro={oscuro})");
            assert!(hay_pliegue(&out, m, (190.0, 110.0), (250.0, 130.0)), "3:1 (oscuro={oscuro})");
            assert!(hay_pliegue(&out, v, (110.0, 210.0), (130.0, 270.0)), "1:3 (oscuro={oscuro})");
            assert!(hay_pliegue(&out, m, (190.0, 210.0), (230.0, 230.0)), "2:1 (oscuro={oscuro})");
            assert!(out.coverage >= FULLY_RECOGNIZED, "cobertura {}", out.coverage);
        }
    }

    /// GARANTIZA que las inclinadas NO se inventan: ni la rejilla gris de un
    /// papel oscuro ni una diagonal a 45 grados producen un pliegue oblicuo (una
    /// 1:2 solapada con la diagonal, o un pliegue sobre la rejilla tenue, serian
    /// pliegues falsos que cambian la fisica del patron).
    #[test]
    fn la_rejilla_y_las_diagonales_no_producen_pliegues_oblicuos() {
        let oblicuos = |out: &RasterOutcome| -> usize {
            out.cp
                .creases
                .iter()
                .filter(|c| {
                    let (a, b) = (out.cp.vertices[c.v0].position, out.cp.vertices[c.v1].position);
                    let (dx, dy) = ((a.x - b.x).abs(), (a.y - b.y).abs());
                    dx > 1.5 && dy > 1.5 && (dx - dy).abs() > 1.5
                })
                .count()
        };
        for oscuro in [false, true] {
            let mut rgba = lienzo_de_rejilla(oscuro, None);
            let azul = tinta(oscuro, CreaseAssignment::Valley);
            linea(&mut rgba, (110, 110), (150, 150), azul); // dos celdas a 45 grados
            linea(&mut rgba, (210, 110), (270, 170), azul); // tres celdas a 45 grados
            let out = parse_png(&a_png(340, 340, &rgba)).expect("importa");
            assert_eq!(oblicuos(&out), 0, "pliegue oblicuo inventado (oscuro={oscuro})");
        }
    }

    /// GARANTIZA que un nudo INTERIOR que se queda con dos pliegues EN ANGULO se
    /// avisa con su posicion: es el 0 GDL que deja plano el patron (Bookman:
    /// cuatro nudos asi). Aqui la vertical k=8 acaba en el nudo (170,110) y de
    /// el sale una 1:2: dos pliegues en angulo y nada mas.
    #[test]
    fn un_nudo_interior_de_grado_2_en_angulo_se_avisa_con_su_posicion() {
        let mut rgba = lienzo_de_rejilla(false, Some((8, 110)));
        linea(&mut rgba, (170, 110), (190, 150), tinta(false, CreaseAssignment::Valley));
        let out = parse_png(&a_png(340, 340, &rgba)).expect("importa");
        let pos = out
            .notes
            .iter()
            .find_map(|n| match n {
                RasterNote::AngledDegreeTwo { positions } => Some(positions.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("debia avisar de los vertices de grado 2: {:?}", out.notes));
        assert_eq!(pos.len(), 1, "solo el nudo (170,110): {pos:?}");
        assert!((pos[0].0 - 170.0).abs() < 1.5 && (pos[0].1 + 110.0).abs() < 1.5, "{pos:?}");
    }

    /// GARANTIZA los limites de la deteccion: ni los vertices de borde ni los
    /// de dos pliegues COLINEALES (un pliegue largo partido en un nudo) cuentan.
    /// Los puntos de una curva tienen dos pliegues en ángulo, y no falta ninguno.
    #[test]
    fn angled_degree_two_ignora_las_curvas() {
        let punto = |k: usize| {
            let a = std::f64::consts::TAU * (k % 48) as f64 / 48.0;
            (6.0 + 4.0 * a.cos(), 5.0 + 3.0 * a.sin())
        };
        let mut trazos: Vec<_> =
            (0..48).map(|k| engine::planar::Segment::mountain(punto(k), punto(k + 1))).collect();
        let hoja = [(0.0, 0.0), (12.0, 0.0), (12.0, 10.0), (0.0, 10.0)];
        let ovalo = engine::planar::planarize_with_border(&hoja, &trazos);
        // Suelto en mitad de la hoja, el óvalo se une al borde con pliegues auxiliares.
        assert!(ovalo.is_err());
        trazos.extend(engine::islands::island_links(&hoja, &trazos));
        let ovalo = engine::planar::planarize_with_border(&hoja, &trazos).expect("planariza");
        assert_eq!(angled_degree_two(&ovalo), vec![]);
    }

    #[test]
    fn angled_degree_two_ignora_bordes_y_colineales() {
        let v = |x: f64, y: f64, b: bool| Vertex {
            position: nalgebra::Point2::new(x, y),
            is_boundary: b,
        };
        let c = |v0, v1| Crease {
            v0,
            v1,
            assignment: CreaseAssignment::Valley,
            target_fold_angle: 0.0,
        };
        // 0: interior con dos pliegues en angulo; 3: interior con dos colineales;
        // 6: vertice de borde con dos en angulo.
        let cp = CreasePattern {
            vertices: vec![
                v(0.0, 0.0, false),
                v(1.0, 0.0, true),
                v(0.0, 1.0, true),
                v(5.0, 5.0, false),
                v(6.0, 5.0, true),
                v(4.0, 5.0, true),
                v(9.0, 0.0, true),
                v(9.0, 1.0, true),
                v(10.0, 0.0, true),
            ],
            creases: vec![c(0, 1), c(0, 2), c(3, 4), c(3, 5), c(6, 7), c(6, 8)],
            faces: Vec::new(),
        };
        assert_eq!(angled_degree_two(&cp), vec![(0.0, 0.0)]);
    }

    fn cp_con(
        vertices: Vec<(f64, f64, bool)>,
        pliegues: Vec<(usize, usize, CreaseAssignment)>,
    ) -> CreasePattern {
        CreasePattern {
            vertices: vertices
                .into_iter()
                .map(|(x, y, b)| Vertex { position: nalgebra::Point2::new(x, y), is_boundary: b })
                .collect(),
            creases: pliegues
                .into_iter()
                .map(|(v0, v1, assignment)| Crease { v0, v1, assignment, target_fold_angle: 0.0 })
                .collect(),
            faces: Vec::new(),
        }
    }

    /// GARANTIZA que un cruce en X de dos rectas, cada una de UN solo color
    /// (colores por tipo, no por montana/valle), incumple Maekawa: 2M+2V en vez
    /// de 3+1. Y que un vertice 3M+1V lo cumple.
    #[test]
    fn mv_diagnosis_cuenta_los_incumplimientos_de_maekawa() {
        use CreaseAssignment::{Mountain as M, Valley as V};
        // Vertice 0: cruce en X, recta horizontal M y vertical V (2M+2V).
        // Vertice 5: 3M+1V.
        let cp = cp_con(
            vec![
                (0.0, 0.0, false),
                (1.0, 0.0, true),
                (-1.0, 0.0, true),
                (0.0, 1.0, true),
                (0.0, -1.0, true),
                (10.0, 0.0, false),
                (11.0, 0.0, true),
                (9.0, 0.0, true),
                (10.0, 1.0, true),
                (10.0, -1.0, true),
            ],
            vec![
                (0, 1, M),
                (0, 2, M),
                (0, 3, V),
                (0, 4, V),
                (5, 6, M),
                (5, 7, M),
                (5, 8, M),
                (5, 9, V),
            ],
        );
        let d = mv_assignment_diagnosis(&cp);
        assert_eq!(d.even_evaluated, 2);
        assert_eq!(d.maekawa_violations, 1);
        assert!(d.odd_vertices.is_empty());
    }

    /// GARANTIZA que un vertice interior de grado 3 (una T) se reporta como
    /// IMPAR con su posicion, y no cuenta entre los evaluados por Maekawa.
    #[test]
    fn mv_diagnosis_localiza_los_vertices_impares() {
        use CreaseAssignment::{Border, Mountain as M, Valley as V};
        let cp = cp_con(
            vec![
                (2.0, 3.0, false),
                (3.0, 3.0, true),
                (1.0, 3.0, true),
                (2.0, 4.0, true),
                (7.0, 7.0, false),
                (8.0, 7.0, true),
            ],
            // El pliegue de borde del vertice 4 no cuenta: queda de grado 1 M/V
            // (impar), y el 0 de grado 3 tambien.
            vec![(0, 1, M), (0, 2, M), (0, 3, V), (4, 5, V), (4, 1, Border)],
        );
        let d = mv_assignment_diagnosis(&cp);
        assert_eq!(d.even_evaluated, 0);
        assert_eq!(d.odd_vertices, vec![(2.0, 3.0), (7.0, 7.0)]);
    }

    /// Lee un patron real de la comunidad de `ORIGAMI_IMG_DIR` (los baja el usuario; no
    /// estan en el repositorio, por eso los tests que los usan van `#[ignore]`:
    /// `cargo test -p formats real -- --ignored --nocapture`).
    fn lee_real(nombre: &str) -> Vec<u8> {
        let dir = std::env::var_os("ORIGAMI_IMG_DIR").expect("define ORIGAMI_IMG_DIR");
        std::fs::read(std::path::PathBuf::from(dir).join(nombre)).expect("el PNG real")
    }

    /// Importa un PNG real y devuelve (v, c del patron PLANARIZADO —las cifras
    /// que da el editor—, cobertura, nudos de grado 2 en
    /// angulo del patron planarizado, avisos de Kawasaki, avisos de Maekawa).
    fn mide_real(nombre: &str) -> (usize, usize, f64, Vec<(f64, f64)>, usize, usize) {
        let bytes = lee_real(nombre);
        let t0 = std::time::Instant::now();
        let out = parse_png(&bytes).expect("importa");
        println!("parse_png: {:?}", t0.elapsed());
        let imported = editor_core::import::document_from_crease_pattern_with(
            &out.cp,
            &editor_core::import::ImportOptions {
                grid_divisions: 1,
                paper_fallback: editor_core::import::PaperFallback::BoundingBox,
                roles: None,
            },
        )
        .expect("documento");
        println!("documento: {:?}", t0.elapsed());
        let planar = imported.document.to_crease_pattern().expect("planariza");
        println!("planariza: {:?}", t0.elapsed());
        // Solo Kawasaki y Maekawa: la validacion completa (rigidez, orden de
        // capas) tarda minutos en debug sobre un patron de 480 pliegues.
        let kawasaki = engine::kawasaki::kawasaki_check(&planar, 1e-9).err().map_or(0, |v| v.len());
        let maekawa = engine::maekawa::maekawa_check(&planar).err().map_or(0, |v| v.len());
        println!(
            "{nombre}: v={} c={} cobertura={:.4} notas={:?} | planar v={} c={} | kawasaki={kawasaki} maekawa={maekawa}",
            out.cp.vertices.len(),
            out.cp.creases.len(),
            out.coverage,
            out.notes,
            planar.vertices.len(),
            planar.creases.len(),
        );
        (
            planar.vertices.len(),
            planar.creases.len(),
            out.coverage,
            angled_degree_two(&planar),
            kawasaki,
            maekawa,
        )
    }

    /// El Bookman real: con las 6 lineas de las esquinas (1:2, 1:3, 2:1) entra
    /// completo, sin nudos de grado 2 en angulo y con Kawasaki y Maekawa limpios.
    /// Antes: v=357, c=476, cobertura 0,966 y cuatro nudos que dejaban el patron
    /// plano en 3D. Depende del archivo del usuario: `#[ignore]`.
    #[test]
    #[ignore = "usa el PNG real del Bookman en ORIGAMI_IMG_DIR"]
    fn real_el_bookman_entra_completo_y_sin_nudos_de_grado_2() {
        let (_, c, cobertura, atascados, kawasaki, maekawa) =
            mide_real("6a7217b012d08a4fd799b072_BookmanCreasePattern.png");
        assert_eq!(c, 482, "debia importar los 6 pliegues que faltaban");
        assert!(cobertura >= FULLY_RECOGNIZED, "cobertura {cobertura}");
        assert!(atascados.is_empty(), "nudos de grado 2 en angulo: {atascados:?}");
        assert_eq!((kawasaki, maekawa), (0, 0), "Kawasaki/Maekawa deben pasar");
    }

    /// Los vertices interiores de grado 3 SIN ningun par colineal: tres
    /// pliegues que no incluyen una recta que atraviese el vertice no tienen
    /// movimiento rigido (mismo criterio que el 0 GDL del motor, pero solo
    /// topologico y sin pasar por la validacion completa, que tarda minutos).
    fn grado_3_sin_par_colineal(cp: &CreasePattern) -> Vec<(f64, f64)> {
        let mut vecinos: Vec<Vec<usize>> = vec![Vec::new(); cp.vertices.len()];
        for c in &cp.creases {
            if !matches!(c.assignment, CreaseAssignment::Border | CreaseAssignment::Flat) {
                vecinos[c.v0].push(c.v1);
                vecinos[c.v1].push(c.v0);
            }
        }
        let mut out = Vec::new();
        for (i, v) in cp.vertices.iter().enumerate() {
            if v.is_boundary || vecinos[i].len() != 3 {
                continue;
            }
            let dir = |j: usize| {
                let d = cp.vertices[j].position - v.position;
                d / d.norm().max(f64::MIN_POSITIVE)
            };
            let d: Vec<_> = vecinos[i].iter().map(|&j| dir(j)).collect();
            let colineal = |a: usize, b: usize| {
                (d[a].x * d[b].y - d[a].y * d[b].x).abs() <= COLLINEAR_SIN && d[a].dot(&d[b]) < 0.0
            };
            if !(colineal(0, 1) || colineal(0, 2) || colineal(1, 2)) {
                out.push((v.position.x, v.position.y));
            }
        }
        out
    }

    /// El hutao real: cuatro celdas llevan las DOS diagonales cruzadas en X y
    /// la de debajo perdia el voto (11 muestras de un color, 9 de otro, y hacian
    /// falta 12): seis vertices de grado 3 que bloqueaban el plegado. Ahora
    /// ninguno. Depende del archivo del usuario: `#[ignore]`.
    #[test]
    #[ignore = "usa el PNG real del hutao en ORIGAMI_IMG_DIR"]
    fn real_el_hutao_no_tiene_vertices_que_bloqueen() {
        let bytes = lee_real("63f6f6353b61ea261d6bee40_hutao.png");
        let out = parse_png(&bytes).expect("importa");
        let imported = editor_core::import::document_from_crease_pattern_with(
            &out.cp,
            &editor_core::import::ImportOptions {
                grid_divisions: 1,
                paper_fallback: editor_core::import::PaperFallback::BoundingBox,
                roles: None,
            },
        )
        .expect("documento");
        let planar = imported.document.to_crease_pattern().expect("planariza");
        let g2 = angled_degree_two(&planar);
        let g3 = grado_3_sin_par_colineal(&planar);
        let maekawa = engine::maekawa::maekawa_check(&planar).err().unwrap_or_default();
        let kawasaki = engine::kawasaki::kawasaki_check(&planar, 1e-9).err().map_or(0, |v| v.len());
        println!("hutao: kawasaki={kawasaki}");
        println!(
            "hutao: c={} grado2={g2:?} grado3={g3:?} maekawa={maekawa:?}",
            planar.creases.len()
        );
        assert!(g2.is_empty(), "grado 2 en angulo: {g2:?}");
        assert!(g3.is_empty(), "grado 3 sin par colineal: {g3:?}");
    }

    /// El GenericMan16 NO debe cambiar con las pendientes nuevas: v551, c650,
    /// cobertura 1,00.
    #[test]
    #[ignore = "usa el PNG real del GenericMan16 en ORIGAMI_IMG_DIR"]
    fn real_el_genericman16_no_cambia() {
        let (v, c, cobertura, _, kawasaki, _) =
            mide_real("6393e21bde2f38ae8719da00_GenericMan16.png");
        assert_eq!((v, c), (551, 650));
        // Antes 32 vertices violaban Kawasaki (residuo max 2,6e-3 rad): era la
        // imprecision del pixel (celdas de 24,34 x 24,36), no del dibujo.
        assert_eq!(kawasaki, 0, "con coordenadas exactas Kawasaki debe pasar");
        assert!(cobertura >= FULLY_RECOGNIZED, "cobertura {cobertura}");
    }
}
