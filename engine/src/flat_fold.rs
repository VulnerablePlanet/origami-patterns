//! Teoría LOCAL completa de plano-plegabilidad de UN vértice.
//!
//! # Qué certifica este módulo (y qué NO)
//!
//! Este módulo certifica **VÉRTICES**, nunca **PATRONES**. Decidir si un crease
//! pattern completo pliega plano es NP-hard, y asignar montaña/valle para que lo
//! sea también lo es (Bern & Hayes, "The complexity of flat origami", SODA'96,
//! pp. 175-183 — el mismo trabajo refutó la conjetura de Hull de que bastaba
//! Kawasaki + bipartición del grafo de caras). Por eso el check por CP se llama
//! [`local_flat_foldability_check`] y NO `flat_fold_check`: su `Ok(())` significa
//! "TODOS los vértices interiores pliegan plano por separado", que es
//! estrictamente más débil que "el patrón pliega plano". Cada vértice puede ser
//! plano-plegable y aun así el patrón global no serlo (las capas de vértices
//! distintos se estorban entre sí, y ese acoplamiento es justo la parte NP-hard).
//!
//! La lección de la Fase 4.2 es sagrada: un nombre que promete más de lo que
//! certifica es un bug de diseño.
//!
//! # La teoría (verificada contra la literatura)
//!
//! Para UN vértice con ángulos sectoriales `α_0..α_{d-1}` en orden cíclico y
//! creases `k_0..k_{d-1}` (donde `α_i` es el sector entre `k_i` y `k_{i+1}`):
//!
//! **Kawasaki-Justin** es NECESARIA Y SUFICIENTE para que EXISTA alguna
//! asignación M/V que pliegue plano: `Σ (−1)^i α_i = 0` (que fuerza `d` par).
//! Ojo: es suficiente para la EXISTENCIA, no dice nada de una asignación
//! concreta. `engine::kawasaki` ya la implementa.
//!
//! **Maekawa** (`|M − V| = 2`) es NECESARIA por asignación, nunca suficiente.
//! `engine::maekawa` ya la implementa.
//!
//! **Big-Little-Big (Hull)** es NECESARIA por asignación: si `α_{i-1} > α_i <
//! α_{i+1}` (mínimo ESTRICTO), entonces `µ(k_i) ≠ µ(k_{i+1})`. Su generalización
//! (Hull) cubre el caso de ángulos IGUALES: en una carrera maximal de sectores
//! iguales `α_i = … = α_j` rodeada a ambos lados por sectores ESTRICTAMENTE
//! mayores, las `j−i+2` creases que la delimitan cumplen `|M − V| ≤ 1`. Como la
//! paridad fija el resto, `|M − V|` vale 0 si el número de creases es par y 1 si
//! es impar. El BLB clásico es el caso `j = i` (2 creases → `|M − V| = 0` →
//! asignaciones opuestas).
//!
//! **Crimp recursivo (Hull / Justin)** es la caracterización COMPLETA por
//! asignación, y es lo que decide de verdad: ver [`vertex_flat_foldable`].
//!
//! El resumen que circula ("BLB + Maekawa caracterizan") es IMPRECISO: BLB
//! generalizado y Maekawa son necesarias pero no bastan; lo que decide es la
//! recursión de crimp, cuyo caso base recoge la información que ninguna
//! condición local por separado ve.
//!
//! # Por qué el caso de ángulos iguales NO es un caso de borde
//!
//! El vértice Miura de grado 4 tiene ángulos `[β, β, π−β, π−β]`: NO tiene ningún
//! mínimo estricto. El BLB clásico es VACÍO en el Miura. Cualquier
//! implementación que solo mire mínimos estrictos no puede ni siquiera decidir
//! el vértice canónico del proyecto. Por eso el decisor trabaja con mínimos NO
//! estrictos y el BLB generalizado se trata explícitamente.

use crate::cp::{CreaseAssignment, CreaseId, CreasePattern, VertexId};
use thiserror::Error;

/// Grado máximo admitido por [`count_flat_foldable_assignments`].
///
/// El conteo enumera las `2^d` asignaciones. Sin tope, un `d` grande cuelga el
/// proceso: colgarse es peor que un error explícito, así que el límite se
/// declara en el tipo. 16 → 65536 asignaciones (milisegundos); los vértices de
/// un editor real rara vez pasan de grado 8.
pub const MAX_COUNT_DEGREE: usize = 16;

/// El conteo exhaustivo no se intenta por encima de [`MAX_COUNT_DEGREE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("grado {degree} por encima del máximo {max} para conteo exhaustivo")]
pub struct DegreeTooLarge {
    pub degree: usize,
    pub max: usize,
}

/// Violación de plano-plegabilidad LOCAL en UN vértice.
///
/// Imita la forma de `KawasakiViolation`/`MaekawaViolation`: lleva datos para
/// EXPLICAR, no un booleano. Es lo que hace posible el feedback por vértice del
/// editor 2D (Fase 4.2).
#[derive(Debug, Clone, PartialEq)]
pub struct FlatFoldViolation {
    pub vertex: VertexId,
    pub kind: FlatFoldViolationKind,
}

/// Motivo concreto por el que la asignación M/V de un vértice no pliega plano.
///
/// El orden de comprobación va de lo más explicable a lo más opaco: primero los
/// teoremas con nombre (Kawasaki, BLB, BLB generalizado), y solo al final
/// [`FlatFoldViolationKind::CrimpStuck`], que es el residuo honesto: "la
/// recursión completa se atascó aquí" cuando ninguna condición local con nombre
/// lo explica.
#[derive(Debug, Clone, PartialEq)]
pub enum FlatFoldViolationKind {
    /// El índice de vértice no existe en el CP.
    VertexOutOfRange,
    /// Geometría no utilizable alrededor del vértice: posición no finita o
    /// crease de longitud cero. Se reporta en vez de entrar en `atan2` sobre
    /// `NaN` (que haría panic en el ordenado de `cp::vertex_star`).
    DegenerateGeometry { crease: CreaseId },
    /// Un vértice INTERIOR tiene una crease `Border`: el papel se acaba ahí, no
    /// hay cono completo de 2π y el teorema no aplica. Es un error de modelado
    /// del CP, no una asignación mala.
    BorderCreaseAtInteriorVertex { crease: CreaseId },
    /// Grado 0 o impar. Ninguna asignación puede plegar plano: Kawasaki exige
    /// grado par, y grado 0 no puede cumplir Maekawa (`|0 − 0| ≠ 2`).
    DegreeNotFoldable { degree: usize },
    /// Kawasaki no se cumple: NINGUNA asignación M/V de este vértice pliega
    /// plano, así que el defecto es de la geometría, no de las M/V.
    /// `residual` = `|Σ (−1)^i α_i|` en radianes (misma métrica que
    /// `KawasakiViolation::residual`).
    Kawasaki { residual: f64 },
    /// Big-Little-Big clásico: `little` es un mínimo ESTRICTO entre `neighbours`
    /// y las dos creases que lo delimitan comparten asignación `shared`.
    BigLittleBig {
        creases: (CreaseId, CreaseId),
        little: f64,
        neighbours: (f64, f64),
        shared: CreaseAssignment,
    },
    /// Big-Little-Big generalizado (Hull): carrera maximal de `run_len` sectores
    /// iguales a `equal_sector`, rodeada por sectores estrictamente mayores, cuyas
    /// `run_len + 1` creases delimitadoras tienen `|M − V| > 1`.
    GeneralizedBigLittleBig {
        creases: Vec<CreaseId>,
        equal_sector: f64,
        run_len: usize,
        mountains: usize,
        valleys: usize,
    },
    /// La recursión de crimp agotó todas las opciones sin llegar al caso base:
    /// esta asignación NO pliega plano, y ninguna condición local con nombre lo
    /// explica por sí sola. Los campos describen el vértice DE PARTIDA (creases
    /// en orden polar CCW y sus sectores), no un cono intermedio de la
    /// recursión: con backtracking no hay un único punto de atasco que señalar,
    /// y lo que el editor necesita saber es qué vértice falla.
    CrimpStuck { creases: Vec<CreaseId>, sectors: Vec<f64> },
}

/// Decide si la asignación M/V ACTUAL de `vertex` pliega plano.
///
/// `Ok(())` significa exactamente: "existe un plegado plano de un entorno
/// pequeño de ESTE vértice compatible con sus M/V actuales". NO significa que el
/// CP pliegue plano (ver el doc del módulo: eso es NP-hard).
///
/// Los vértices de BORDE devuelven `Ok(())`: el teorema no aplica ahí, y se
/// ignoran SIEMPRE, igual que en `kawasaki_check`. Es la convención del engine.
///
/// `tolerance`: radianes. Decide cuándo dos sectores son "iguales" y cuándo uno
/// es "estrictamente mayor". 1e-9 rad para fixtures exactos, coherente con
/// `kawasaki_check`. Aviso honesto: la igualdad con tolerancia NO es transitiva,
/// así que las carreras de sectores iguales se construyen comparando SIEMPRE
/// contra el primer elemento de la carrera (no contra el anterior). Es una
/// decisión de determinismo, no un teorema.
pub fn vertex_flat_foldable(
    cp: &CreasePattern,
    vertex: VertexId,
    tolerance: f64,
) -> Result<(), FlatFoldViolation> {
    match vertex_flat_foldable_kind(cp, vertex, tolerance) {
        None => Ok(()),
        Some(kind) => Err(FlatFoldViolation { vertex, kind }),
    }
}

/// Comprueba la plano-plegabilidad LOCAL de todos los vértices interiores.
///
/// El nombre lleva `local` a propósito y no es negociable: `Ok(())` certifica
/// que CADA vértice interior pliega plano POR SEPARADO con su asignación M/V
/// actual. NO certifica que el CP pliegue plano — decidir eso es NP-hard (Bern &
/// Hayes, SODA'96) y este módulo no lo intenta. Llamarlo `flat_fold_check` sería
/// prometer lo que no certifica.
///
/// Estrictamente más fuerte que `kawasaki_check` + `maekawa_check` juntos: hay
/// vértices que pasan ambos y no pliegan plano (ver
/// `engine/tests/flat_fold_test.rs`).
///
/// Salida determinista: violaciones en orden ascendente de `VertexId`, una por
/// vértice (la primera de la cadena de comprobaciones).
pub fn local_flat_foldability_check(
    cp: &CreasePattern,
    tolerance: f64,
) -> Result<(), Vec<FlatFoldViolation>> {
    let mut violations = Vec::new();
    for v in cp.interior_vertices() {
        if let Some(kind) = vertex_flat_foldable_kind(cp, v, tolerance) {
            violations.push(FlatFoldViolation { vertex: v, kind });
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// Cuenta las asignaciones M/V plano-plegables de un vértice con esos ángulos
/// sectoriales, en orden cíclico (`sector_angles[i]` = sector entre la crease
/// `i` y la `i+1`).
///
/// Enumera las `2^d` asignaciones y decide cada una con la recursión de crimp:
/// exacto, sin fórmula cerrada. Hull da recursiones cerradas para el caso
/// genérico, pero el caso de carreras de ángulos iguales (que es el del Miura)
/// exige análisis caso a caso; enumerar es más corto y demostrablemente
/// correcto, a cambio del tope [`MAX_COUNT_DEGREE`].
///
/// NO se exige `Σ α_i = 2π`: la función cuenta sobre el cono definido por los
/// ángulos dados, así es directamente reutilizable sobre los conos REDUCIDOS que
/// produce el crimp. En un vértice real de un CP la suma es 2π por construcción.
///
/// Ángulos no finitos o `≤ 0` → 0: es un cono degenerado, fuera del dominio del
/// teorema. Devolver 0 (y no un error) es lo honesto: no hay ninguna asignación
/// que pliegue plano algo que no es un cono.
pub fn count_flat_foldable_assignments(
    sector_angles: &[f64],
    tolerance: f64,
) -> Result<usize, DegreeTooLarge> {
    let d = sector_angles.len();
    if d > MAX_COUNT_DEGREE {
        return Err(DegreeTooLarge { degree: d, max: MAX_COUNT_DEGREE });
    }
    if d == 0 || !d.is_multiple_of(2) {
        return Ok(0);
    }
    if sector_angles.iter().any(|a| !a.is_finite() || *a <= 0.0) {
        return Ok(0);
    }
    if kawasaki_residual(sector_angles) > tolerance {
        return Ok(0);
    }
    let count = (0u32..(1u32 << d))
        .filter(|&mask| assignment_foldable(sector_angles, mask, tolerance))
        .count();
    Ok(count)
}

/// Decide si UNA asignación M/V (`mountain_mask`: el bit `i` = crease `i` es
/// montaña) pliega plano un cono con esos sectores cíclicos. Es el oráculo
/// por tupla del asignador M/V: Kawasaki + BLB (clásico y generalizado) + crimp,
/// exactamente la cadena de `vertex_flat_foldable_kind`, así que una tabla
/// construida con él coincide con el validador (test cruzado en
/// `assignment::table`).
///
/// Precondición: `sectors.len() <= 32` (la máscara es `u32`) y sectores finitos.
/// Grado 0 o impar → `false`.
pub(crate) fn assignment_foldable(sectors: &[f64], mountain_mask: u32, tolerance: f64) -> bool {
    let d = sectors.len();
    debug_assert!(d <= 32, "la mascara u32 no cubre el grado {d}");
    if d == 0 || !d.is_multiple_of(2) {
        return false;
    }
    if kawasaki_residual(sectors) > tolerance {
        return false;
    }
    let star = Star {
        ids: (0..d).collect(),
        mountain: (0..d).map(|i| mountain_mask & (1 << i) != 0).collect(),
        sectors: sectors.to_vec(),
    };
    blb_scan(&star, tolerance).is_none() && crimp_foldable(&star, tolerance)
}

// ===========================================================================
// Núcleo
// ===========================================================================

/// Estrella ordenada de un vértice: creases en orden polar CCW y los sectores
/// entre ellas. Invariante: `sectors[i]` es el sector entre `ids[i]` e
/// `ids[(i+1) % d]`, y las tres listas tienen la misma longitud `d`.
#[derive(Debug, Clone)]
struct Star {
    ids: Vec<CreaseId>,
    /// `true` = montaña. Solo hay dos valores posibles porque el constructor ya
    /// rechazó `Border` y `fold_sector_angles` excluye `Flat`.
    mountain: Vec<bool>,
    sectors: Vec<f64>,
}

impl Star {
    fn degree(&self) -> usize {
        self.sectors.len()
    }
}

fn vertex_flat_foldable_kind(
    cp: &CreasePattern,
    vertex: VertexId,
    tolerance: f64,
) -> Option<FlatFoldViolationKind> {
    if vertex >= cp.vertices.len() {
        return Some(FlatFoldViolationKind::VertexOutOfRange);
    }
    // Los vértices de borde se ignoran SIEMPRE: el teorema no aplica.
    if cp.vertices[vertex].is_boundary {
        return None;
    }
    let star = match build_star(cp, vertex) {
        Ok(star) => star,
        Err(kind) => return Some(kind),
    };
    let d = star.degree();
    if d == 0 || !d.is_multiple_of(2) {
        return Some(FlatFoldViolationKind::DegreeNotFoldable { degree: d });
    }
    let residual = kawasaki_residual(&star.sectors);
    if residual > tolerance {
        return Some(FlatFoldViolationKind::Kawasaki { residual });
    }
    // BLB (clásico y generalizado) primero: son condiciones NECESARIAS con
    // nombre y con datos explicables. La recursión de crimp también las
    // detectaría (indirectamente), pero reportaría `CrimpStuck` sobre un cono
    // reducido que ya no le dice nada al usuario del editor.
    if let Some(kind) = blb_scan(&star, tolerance) {
        return Some(kind);
    }
    if crimp_foldable(&star, tolerance) {
        None
    } else {
        Some(FlatFoldViolationKind::CrimpStuck {
            creases: star.ids.clone(),
            sectors: star.sectors.clone(),
        })
    }
}

/// Construye la estrella ordenada reutilizando `cp::vertex_star` (orden polar) y
/// `cp::fold_sector_angles` (sectores ignorando aristas `Flat`).
///
/// Ambas funciones ordenan por el MISMO `atan2` con un sort estable sobre la
/// lista de creases en orden de índice, así que sus órdenes cíclicos coinciden
/// elemento a elemento tras filtrar las `Flat`. Aquí no se reimplementa nada de
/// geometría: solo se cruzan las dos vistas que `cp.rs` ya expone.
///
/// La finitud se comprueba ANTES de llamarlas: ambas hacen `partial_cmp`
/// seguido de `unwrap`, que haría panic con `NaN`. `cp.rs` no se toca en esta
/// fase, así que la guarda vive aquí.
fn build_star(cp: &CreasePattern, vertex: VertexId) -> Result<Star, FlatFoldViolationKind> {
    let origin = cp.vertices[vertex].position;
    if !origin.x.is_finite() || !origin.y.is_finite() {
        // Sin creases incidentes no hay id que reportar; se usa el primer
        // incidente si existe, y si no, grado 0 lo recogerá el llamador.
        if let Some((i, _)) =
            cp.creases.iter().enumerate().find(|(_, c)| c.v0 == vertex || c.v1 == vertex)
        {
            return Err(FlatFoldViolationKind::DegenerateGeometry { crease: i });
        }
        return Ok(Star { ids: Vec::new(), mountain: Vec::new(), sectors: Vec::new() });
    }
    // TODAS las incidentes (incluidas `Flat`): `vertex_star` las ordena a todas,
    // así que cualquiera con posición no finita haría panic dentro.
    for (i, c) in cp.creases.iter().enumerate() {
        let other = if c.v0 == vertex {
            c.v1
        } else if c.v1 == vertex {
            c.v0
        } else {
            continue;
        };
        if other >= cp.vertices.len() {
            return Err(FlatFoldViolationKind::DegenerateGeometry { crease: i });
        }
        let p = cp.vertices[other].position;
        if !p.x.is_finite() || !p.y.is_finite() {
            return Err(FlatFoldViolationKind::DegenerateGeometry { crease: i });
        }
        let d = p - origin;
        if d.x == 0.0 && d.y == 0.0 {
            return Err(FlatFoldViolationKind::DegenerateGeometry { crease: i });
        }
    }

    let mut ids = Vec::new();
    let mut mountain = Vec::new();
    for id in cp.vertex_star(vertex) {
        match cp.creases[id].assignment {
            // `fold_sector_angles` no las cuenta como divisorias de sector.
            CreaseAssignment::Flat => continue,
            CreaseAssignment::Mountain => mountain.push(true),
            CreaseAssignment::Valley => mountain.push(false),
            // Border Y Cut son fronteras del papel: en un vértice INTERIOR
            // son un error de modelado, no una asignación plegable (los
            // vértices de un corte deben venir marcados is_boundary — la
            // cirugía de `planar` lo garantiza para sus salidas).
            CreaseAssignment::Border | CreaseAssignment::Cut => {
                return Err(FlatFoldViolationKind::BorderCreaseAtInteriorVertex { crease: id })
            }
        }
        ids.push(id);
    }
    let sectors = cp.fold_sector_angles(vertex);
    if sectors.len() != ids.len() {
        // Invariante roto entre las dos vistas de `cp.rs`. No se hace panic:
        // se reporta como geometría inutilizable.
        let crease = ids.first().copied().unwrap_or(0);
        return Err(FlatFoldViolationKind::DegenerateGeometry { crease });
    }
    Ok(Star { ids, mountain, sectors })
}

/// `|Σ (−1)^i α_i|`. Misma métrica que `KawasakiViolation::residual`.
fn kawasaki_residual(sectors: &[f64]) -> f64 {
    let mut acc = 0.0;
    for (i, s) in sectors.iter().enumerate() {
        if i % 2 == 0 {
            acc += s;
        } else {
            acc -= s;
        }
    }
    acc.abs()
}

/// Big-Little-Big clásico y generalizado sobre la estrella COMPLETA (sin
/// reducir). Devuelve la primera violación en orden ascendente de índice de
/// carrera para que la salida sea determinista.
///
/// Recorre las carreras maximales de sectores iguales que están rodeadas a
/// AMBOS lados por sectores estrictamente mayores. Si todos los sectores son
/// iguales no hay ninguna carrera así y el lema es VACÍO (correcto: no hay
/// "big" que acote). Ese caso lo decide la recursión de crimp.
fn blb_scan(star: &Star, tolerance: f64) -> Option<FlatFoldViolationKind> {
    let d = star.degree();
    if d < 3 {
        return None;
    }
    for start in 0..d {
        let Some(len) = bounded_equal_run_len(star, start, tolerance) else {
            continue;
        };
        // Creases delimitadoras de la carrera: k_start .. k_{start+len}.
        let creases: Vec<CreaseId> = (0..=len).map(|o| star.ids[(start + o) % d]).collect();
        let mountains = (0..=len).filter(|o| star.mountain[(start + o) % d]).count();
        let valleys = len + 1 - mountains;
        if mountains.abs_diff(valleys) <= 1 {
            continue;
        }
        if len == 1 {
            let prev = (start + d - 1) % d;
            let next = (start + 1) % d;
            let shared = if star.mountain[start] {
                CreaseAssignment::Mountain
            } else {
                CreaseAssignment::Valley
            };
            return Some(FlatFoldViolationKind::BigLittleBig {
                creases: (star.ids[start], star.ids[next]),
                little: star.sectors[start],
                neighbours: (star.sectors[prev], star.sectors[next]),
                shared,
            });
        }
        return Some(FlatFoldViolationKind::GeneralizedBigLittleBig {
            creases,
            equal_sector: star.sectors[start],
            run_len: len,
            mountains,
            valleys,
        });
    }
    None
}

/// Longitud de la carrera maximal de sectores iguales que EMPIEZA en `start`,
/// si y solo si `start` es su primer elemento y la carrera está rodeada a ambos
/// lados por sectores estrictamente mayores. `None` en cualquier otro caso.
///
/// La igualdad se mide SIEMPRE contra `sectors[start]` (no contra el anterior):
/// `≈` con tolerancia no es transitiva y encadenar comparaciones haría que la
/// carrera dependiera del punto de arranque. Determinismo por encima de
/// elegancia.
fn bounded_equal_run_len(star: &Star, start: usize, tolerance: f64) -> Option<usize> {
    let d = star.degree();
    let a = star.sectors[start];
    // `start` debe ser el PRIMER elemento: el anterior es estrictamente mayor.
    let prev = star.sectors[(start + d - 1) % d];
    if prev - a <= tolerance {
        return None;
    }
    let mut len = 1usize;
    while len < d {
        let next = star.sectors[(start + len) % d];
        if (next - a).abs() <= tolerance {
            len += 1;
            continue;
        }
        // Cierra la carrera: el siguiente debe ser estrictamente mayor.
        return if next - a > tolerance { Some(len) } else { None };
    }
    None
}

/// Recursión de crimp (Hull / Justin): `true` si la asignación pliega plano.
///
/// Reducción: si `α_i` es un mínimo GLOBAL del cono (luego, en particular, un
/// mínimo no estricto: `α_{i-1} ≥ α_i ≤ α_{i+1}`, así que la solapa cabe) y sus
/// creases `k_i`, `k_{i+1}` tienen asignación opuesta, se puede crimpar:
/// desaparecen `k_i` y `k_{i+1}` y los tres sectores `α_{i-1}, α_i, α_{i+1}` se
/// funden en `α_{i-1} − α_i + α_{i+1}` (que es > 0 y conserva `|Σ (−1)^i α_i|`,
/// luego Kawasaki se preserva por la reducción). Caso base: grado 2 con los dos
/// sectores iguales y las dos creases del MISMO tipo.
///
/// Se prueban TODOS los crimps disponibles en la carrera de mínimos (backtracking,
/// en orden ascendente de índice → determinista), no solo el primero. La
/// literatura describe un algoritmo lineal que crimpa greedy; explorar todas las
/// opciones es al menos tan completo y evita depender de que "cualquier crimp es
/// seguro", que es exactamente el punto delicado cuando hay ángulos iguales. El
/// coste es exponencial en el peor caso (cono con todos los ángulos iguales);
/// en la práctica el primer crimp casi siempre cierra. LÍMITE DECLARADO, no
/// escondido.
///
/// Por qué basta con mirar los mínimos GLOBALES: el sector más pequeño tiene que
/// quedar tapado por sus vecinos en cualquier plegado plano, y el BLB
/// generalizado garantiza que si la asignación pliega plano hay al menos un par
/// de creases opuestas adyacentes dentro de la carrera de mínimos (si todas las
/// `len+1` creases delimitadoras fueran iguales, `|M − V| = len+1 ≥ 2 > 1`,
/// contradiciendo el lema).
fn crimp_foldable(star: &Star, tolerance: f64) -> bool {
    let d = star.degree();
    if d == 0 || !d.is_multiple_of(2) {
        return false;
    }
    if d == 2 {
        let equal = (star.sectors[0] - star.sectors[1]).abs() <= tolerance;
        let same = star.mountain[0] == star.mountain[1];
        return equal && same;
    }
    let min = star.sectors.iter().copied().fold(f64::INFINITY, f64::min);
    for i in 0..d {
        if (star.sectors[i] - min).abs() > tolerance {
            continue;
        }
        if star.mountain[i] == star.mountain[(i + 1) % d] {
            continue;
        }
        if crimp_foldable(&crimp(star, i), tolerance) {
            return true;
        }
    }
    false
}

/// Crimpa el sector `i`: elimina las creases `k_i` y `k_{i+1}` y funde los
/// sectores `α_{i-1}, α_i, α_{i+1}` en `α_{i-1} − α_i + α_{i+1}`.
///
/// La lista resultante se reconstruye arrancando en la crease `k_{i-1}` (que
/// sobrevive) para mantener el invariante `sectors[j]` = sector entre `ids[j]` e
/// `ids[j+1]`. Precondición: `d ≥ 4` (con `d = 4`, `i-1` e `i+1` siguen siendo
/// índices distintos entre sí y de `i`).
fn crimp(star: &Star, i: usize) -> Star {
    let d = star.degree();
    let prev = (i + d - 1) % d;
    let next = (i + 1) % d;
    let merged = star.sectors[prev] - star.sectors[i] + star.sectors[next];

    let mut ids = vec![star.ids[prev]];
    let mut mountain = vec![star.mountain[prev]];
    let mut sectors = vec![merged];
    let mut j = (next + 1) % d;
    while j != prev {
        ids.push(star.ids[j]);
        mountain.push(star.mountain[j]);
        sectors.push(star.sectors[j]);
        j = (j + 1) % d;
    }
    Star { ids, mountain, sectors }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    const TOL: f64 = 1e-9;

    /// Cuenta con `assignment_foldable` las máscaras plegables de un cono.
    fn contar_por_mascara(sectors: &[f64]) -> usize {
        let d = sectors.len();
        (0u32..(1u32 << d)).filter(|&m| assignment_foldable(sectors, m, TOL)).count()
    }

    #[test]
    fn assignment_foldable_igual_al_conteo() {
        let beta = 62.0_f64.to_radians();
        let casos: Vec<(&str, Vec<f64>, usize)> = vec![
            // Miura: 6 asignaciones (ver `miura_degree4_vertex_has_six_...`).
            ("miura", vec![beta, beta, PI - beta, PI - beta], 6),
            // Waterbomb: grado 8 equiangular.
            ("waterbomb", vec![PI / 4.0; 8], 0),
            // Grado 4 genérico: 4 asignaciones.
            ("generico4", vec![0.8, 1.2, PI - 0.8, PI - 1.2], 4),
            // Kawasaki roto: ninguna.
            ("kawasaki_roto", vec![1.0, 1.0, 1.0, PI * 2.0 - 3.0], 0),
            // Grado impar: ninguna.
            ("impar", vec![2.0 * PI / 3.0; 3], 0),
        ];
        for (nombre, sectors, esperado_fijo) in casos {
            let por_conteo = count_flat_foldable_assignments(&sectors, TOL).unwrap();
            let por_mascara = contar_por_mascara(&sectors);
            assert_eq!(por_mascara, por_conteo, "{nombre}: mascara != conteo");
            if nombre != "waterbomb" {
                assert_eq!(por_conteo, esperado_fijo, "{nombre}: cifra de referencia");
            } else {
                // El conteo del waterbomb se mide, no se asume: debe ser NO trivial.
                assert!(por_conteo > 0, "waterbomb sin ninguna asignacion plegable");
            }
        }
    }
}
