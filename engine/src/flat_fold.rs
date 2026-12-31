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
use serde::{Deserialize, Serialize};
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

/// Estrella para el asignador: creases M/V en orden polar, su color dibujado (`true` =
/// montaña) y los sectores.
pub(crate) type StarParts = (Vec<CreaseId>, Vec<bool>, Vec<f64>);

/// Estrella de `vertex` para el asignador: creases M/V en orden polar, su color
/// dibujado (`true` = montaña) y los sectores cíclicos. Reutiliza `build_star`
/// (mismas guardas y mismo orden que el validador). `Err` = el vértice no se
/// puede modelar (borde en un interior, geometría degenerada, ...).
pub(crate) fn assignment_star(
    cp: &CreasePattern,
    vertex: VertexId,
) -> Result<StarParts, FlatFoldViolationKind> {
    let star = build_star(cp, vertex)?;
    Ok((star.ids, star.mountain, star.sectors))
}

/// Decide si UNA asignación M/V pliega plano el entorno de un vértice de BORDE: el abanico
/// ABIERTO de `d` pliegues entre los dos bordes del papel, con `sectors.len() == d + 1`
/// (`sectors[0]` y `sectors[d]` tocan el borde; el pliegue `i` separa `sectors[i]` de
/// `sectors[i+1]`). `mountain_mask`: el bit `i` = el pliegue `i` es montaña.
///
/// Es el problema 1D ABIERTO (el arco alrededor del vértice, de longitud = ángulo): pliega plano
/// si y solo si se reduce a un solo segmento con CRIMPS (segmento interior no mayor que sus dos
/// vecinos, entre pliegues opuestos: los tres se funden en `a − b + c`) y DOBLECES DE EXTREMO
/// (segmento extremo no mayor que su vecino: se dobla encima, con cualquier M/V). Arkin, Bender,
/// Demaine, Demaine, Mitchell, Sethia y Skiena, «When can you fold a map?», CGTA 29 (2004) §3.
/// Como en [`crimp_foldable`], vale la primera reducción disponible: ninguna estropea a las demás.
///
/// A diferencia del vértice interior no hay Kawasaki ni paridad: el borde cierra el abanico, y
/// sin pliegues (`d == 0`) es papel liso. Comprobado contra el resolvedor de capas en tiras y
/// abanicos (`borde_predicado_contra_oraculo*`). Exacto mientras el abanico no pase de 2π (el
/// arco plegado no da la vuelta).
///
/// Precondición: `d <= 32`. Sectores no finitos o `<= 0`, o lista vacía → `false`.
pub(crate) fn border_assignment_foldable(
    sectors: &[f64],
    mountain_mask: u32,
    tolerance: f64,
) -> bool {
    let Some(d) = sectors.len().checked_sub(1) else {
        return false;
    };
    debug_assert!(d <= 32, "la mascara u32 no cubre el grado {d}");
    if sectors.iter().any(|a| !a.is_finite() || *a <= 0.0) {
        return false;
    }
    let mountain: Vec<bool> = (0..d).map(|i| mountain_mask & (1 << i) != 0).collect();
    open_foldable(sectors, &mountain, tolerance)
}

/// Estrella ABIERTA de un vértice de BORDE para el asignador: pliegues M/V en orden polar CCW
/// del primer borde al segundo, su color dibujado (`true` = montaña) y los `d + 1` sectores
/// (ver [`border_assignment_foldable`]). Las aristas `Flat` no cuentan (como en el interior).
///
/// `Err` = el vértice no se puede modelar: geometría degenerada (mismas guardas que
/// [`build_star`]), un número de bordes distinto de 2 con pliegues (pellizco), o pliegues a
/// ambos lados de los bordes. Sin pliegues: listas vacías.
pub(crate) fn border_assignment_star(
    cp: &CreasePattern,
    vertex: VertexId,
) -> Result<StarParts, FlatFoldViolationKind> {
    use std::f64::consts::TAU;
    if vertex >= cp.vertices.len() {
        return Err(FlatFoldViolationKind::VertexOutOfRange);
    }
    let origin = cp.vertices[vertex].position;
    if !origin.x.is_finite() || !origin.y.is_finite() {
        return match first_incident(cp, vertex) {
            Some(crease) => Err(FlatFoldViolationKind::DegenerateGeometry { crease }),
            None => Ok((Vec::new(), Vec::new(), Vec::new())),
        };
    }
    check_incident_geometry(cp, vertex)?;
    let star = cp.vertex_star(vertex);
    let border = |id: CreaseId| {
        matches!(cp.creases[id].assignment, CreaseAssignment::Border | CreaseAssignment::Cut)
    };
    let fold = |id: CreaseId| cp.creases[id].assignment.is_fold();
    if !star.iter().any(|&id| fold(id)) {
        return Ok((Vec::new(), Vec::new(), Vec::new()));
    }
    let bordes: Vec<usize> = (0..star.len()).filter(|&p| border(star[p])).collect();
    if bordes.len() != 2 {
        let crease = bordes.first().map(|&p| star[p]).unwrap_or(star[0]);
        return Err(FlatFoldViolationKind::DegenerateGeometry { crease });
    }
    let (b0, b1) = (bordes[0], bordes[1]);
    let dentro = |p: usize| p > b0 && p < b1;
    let pliegues: Vec<usize> = (0..star.len()).filter(|&p| fold(star[p])).collect();
    // El papel es el arco entre los dos bordes que contiene los pliegues.
    let (inicio, fin) = if pliegues.iter().all(|&p| dentro(p)) {
        (b0, b1)
    } else if pliegues.iter().all(|&p| !dentro(p)) {
        (b1, b0)
    } else {
        return Err(FlatFoldViolationKind::DegenerateGeometry { crease: star[pliegues[0]] });
    };
    let angulo = |id: CreaseId| {
        let c = &cp.creases[id];
        let other = if c.v0 == vertex { c.v1 } else { c.v0 };
        let d = cp.vertices[other].position - origin;
        d.y.atan2(d.x)
    };
    let mut ids = Vec::new();
    let mut mountain = Vec::new();
    let mut sectors = Vec::new();
    let mut previo = angulo(star[inicio]);
    let mut p = (inicio + 1) % star.len();
    loop {
        let id = star[p];
        if p == fin || fold(id) {
            let a = angulo(id);
            let mut s = a - previo;
            if s <= 0.0 {
                s += TAU;
            }
            sectors.push(s);
            previo = a;
            if p == fin {
                break;
            }
            ids.push(id);
            mountain.push(cp.creases[id].assignment == CreaseAssignment::Mountain);
        }
        p = (p + 1) % star.len();
    }
    Ok((ids, mountain, sectors))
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
        if let Some(crease) = first_incident(cp, vertex) {
            return Err(FlatFoldViolationKind::DegenerateGeometry { crease });
        }
        return Ok(Star { ids: Vec::new(), mountain: Vec::new(), sectors: Vec::new() });
    }
    check_incident_geometry(cp, vertex)?;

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

/// Primera crease incidente a `vertex`, en orden de índice.
fn first_incident(cp: &CreasePattern, vertex: VertexId) -> Option<CreaseId> {
    cp.creases.iter().position(|c| c.v0 == vertex || c.v1 == vertex)
}

/// Guarda de geometría de la estrella: TODAS las incidentes (incluidas `Flat`), porque
/// `vertex_star` las ordena a todas y cualquiera con posición no finita haría panic dentro.
/// Precondición: la posición de `vertex` es finita.
fn check_incident_geometry(
    cp: &CreasePattern,
    vertex: VertexId,
) -> Result<(), FlatFoldViolationKind> {
    let origin = cp.vertices[vertex].position;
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
    Ok(())
}

/// Reducción 1D abierta de [`border_assignment_foldable`]: `sectors.len() == mountain.len() + 1`.
/// Se hace la primera reducción que valga, como en [`crimp_foldable`].
fn open_foldable(sectors: &[f64], mountain: &[bool], tolerance: f64) -> bool {
    let (mut s, mut m) = (sectors.to_vec(), mountain.to_vec());
    while let Some(last) = m.len().checked_sub(1) {
        if s[0] - s[1] <= tolerance {
            // Doblez del extremo izquierdo: el primer segmento no es mayor que su vecino.
            s.remove(0);
            m.remove(0);
        } else if s[last + 1] - s[last] <= tolerance {
            s.pop();
            m.pop();
        } else {
            // Crimp: el segmento interior `i` (entre los pliegues `i-1` e `i`).
            let crimp = (1..=last).find(|&i| {
                s[i] - s[i - 1] <= tolerance && s[i] - s[i + 1] <= tolerance && m[i - 1] != m[i]
            });
            let Some(i) = crimp else { return false };
            let merged = s[i - 1] - s[i] + s[i + 1];
            s.splice(i - 1..=i + 1, [merged]);
            m.drain(i - 1..=i);
        }
    }
    true
}

/// `|Σ (−1)^i α_i|`. Misma métrica que `KawasakiViolation::residual`.
pub(crate) fn kawasaki_residual(sectors: &[f64]) -> f64 {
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
/// Se hace el PRIMER crimp que valga, sin volver atrás: si la asignación pliega plano, sigue
/// plegando tras cualquiera de ellos (Bern y Hayes, «The complexity of flat origami», SODA 1996).
/// Probarlos todos era exponencial con los ángulos iguales, y el centro de un patrón de radios no
/// se decidía nunca. Comprobado contra la búsqueda exhaustiva en
/// `la_primera_reduccion_decide_como_probarlas_todas`.
///
/// Por qué basta con mirar los mínimos GLOBALES: el sector más pequeño tiene que
/// quedar tapado por sus vecinos en cualquier plegado plano, y el BLB
/// generalizado garantiza que si la asignación pliega plano hay al menos un par
/// de creases opuestas adyacentes dentro de la carrera de mínimos (si todas las
/// `len+1` creases delimitadoras fueran iguales, `|M − V| = len+1 ≥ 2 > 1`,
/// contradiciendo el lema).
fn crimp_foldable(star: &Star, tolerance: f64) -> bool {
    let mut star = star.clone();
    if star.degree() == 0 || !star.degree().is_multiple_of(2) {
        return false;
    }
    while star.degree() > 2 {
        let d = star.degree();
        let min = star.sectors.iter().copied().fold(f64::INFINITY, f64::min);
        let next = (0..d).find(|&i| {
            (star.sectors[i] - min).abs() <= tolerance
                && star.mountain[i] != star.mountain[(i + 1) % d]
        });
        let Some(i) = next else { return false };
        star = crimp(&star, i);
    }
    (star.sectors[0] - star.sectors[1]).abs() <= tolerance && star.mountain[0] == star.mountain[1]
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

    /// La búsqueda con vuelta atrás por TODAS las reducciones, para comparar.
    fn cerrado_exhaustivo(star: &Star) -> bool {
        let d = star.degree();
        if d == 2 {
            return (star.sectors[0] - star.sectors[1]).abs() <= TOL
                && star.mountain[0] == star.mountain[1];
        }
        let min = star.sectors.iter().copied().fold(f64::INFINITY, f64::min);
        (0..d)
            .filter(|&i| (star.sectors[i] - min).abs() <= TOL)
            .filter(|&i| star.mountain[i] != star.mountain[(i + 1) % d])
            .any(|i| cerrado_exhaustivo(&crimp(star, i)))
    }

    /// Reparte `total` en `n` sectores enteros de 1 a 4.
    fn repartos(n: usize, total: usize) -> Vec<Vec<usize>> {
        if n == 0 {
            return if total == 0 { vec![vec![]] } else { vec![] };
        }
        (1..=total.min(4))
            .flat_map(|x| {
                repartos(n - 1, total - x).into_iter().map(move |r| [vec![x], r].concat())
            })
            .collect()
    }

    /// GARANTIZA que quedarse con la primera reducción decide lo mismo que probarlas todas: en
    /// TODOS los vértices de hasta 8 pliegues con ángulos enteros de 1 a 4 (llenos de empates).
    #[test]
    fn la_primera_reduccion_decide_como_probarlas_todas() {
        let (mut si, mut no) = (0, 0);
        for medio in 2..=4 {
            for total in medio..=8 {
                let mitades = repartos(medio, total);
                for (a, b) in mitades.iter().flat_map(|a| mitades.iter().map(move |b| (a, b))) {
                    let sectors: Vec<f64> =
                        a.iter().zip(b).flat_map(|(&x, &y)| [x as f64, y as f64]).collect();
                    for m in 0u32..1 << (2 * medio) {
                        let mountain = (0..2 * medio).map(|i| m & (1 << i) != 0).collect();
                        let star = Star {
                            ids: (0..2 * medio).collect(),
                            mountain,
                            sectors: sectors.clone(),
                        };
                        let bien = cerrado_exhaustivo(&star);
                        assert_eq!(crimp_foldable(&star, TOL), bien, "{sectors:?} {m:b}");
                        *(if bien { &mut si } else { &mut no }) += 1;
                    }
                }
            }
        }
        assert!(si > 1000 && no > 1000, "{si} {no}");
    }

    /// Lo mismo para el abanico del borde.
    fn abierto_exhaustivo(s: &[f64], m: &[bool]) -> bool {
        let d = m.len();
        d == 0
            || (s[0] - s[1] <= TOL && abierto_exhaustivo(&s[1..], &m[1..]))
            || (s[d] - s[d - 1] <= TOL && abierto_exhaustivo(&s[..d], &m[..d - 1]))
            || (1..d).any(|i| {
                s[i] - s[i - 1] <= TOL && s[i] - s[i + 1] <= TOL && m[i - 1] != m[i] && {
                    let t = [&s[..i - 1], &[s[i - 1] - s[i] + s[i + 1]], &s[i + 2..]].concat();
                    abierto_exhaustivo(&t, &[&m[..i - 1], &m[i + 1..]].concat())
                }
            })
    }

    #[test]
    fn en_el_borde_la_primera_reduccion_decide_como_probarlas_todas() {
        let (mut si, mut no) = (0, 0);
        for d in 1u32..=6 {
            for caso in 0..4u32.pow(d + 1) {
                let s: Vec<f64> = (0..=d).map(|i| f64::from(caso / 4u32.pow(i) % 4 + 1)).collect();
                for mascara in 0u32..1 << d {
                    let m: Vec<bool> = (0..d).map(|i| mascara & (1 << i) != 0).collect();
                    let bien = abierto_exhaustivo(&s, &m);
                    assert_eq!(open_foldable(&s, &m, TOL), bien, "{s:?} {m:?}");
                    *(if bien { &mut si } else { &mut no }) += 1;
                }
            }
        }
        assert!(si > 1000 && no > 1000, "{si} {no}");
    }

    /// GARANTIZA que un vértice con muchos pliegues iguales (el centro de un patrón de radios) se
    /// decide al momento: probando todas las reducciones no se acababa nunca.
    #[test]
    fn un_centro_con_muchos_radios_iguales_se_decide_al_momento() {
        for d in [16usize, 32, 96] {
            let estrella = |montes: usize| Star {
                ids: (0..d).collect(),
                // Alternos, con el sobrante de montes seguido.
                mountain: (0..d).map(|i| i % 2 == 0 || i / 2 < montes - d / 2).collect(),
                sectors: vec![2.0 * PI / d as f64; d],
            };
            assert!(crimp_foldable(&estrella(d / 2 + 1), TOL), "{d} radios");
            assert!(!crimp_foldable(&estrella(d / 2 + 2), TOL), "{d} radios con un monte de más");
        }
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

    // --- Vértices de BORDE: predicado 1D abierto contra el oráculo de capas -------------

    use crate::cp::{Crease, Face, Vertex};
    use crate::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
    use nalgebra::Point2;
    use proptest::prelude::*;

    fn arista(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
        Crease { v0, v1, assignment, target_fold_angle: 0.0 }
    }

    fn mv(mountain: bool) -> CreaseAssignment {
        if mountain {
            CreaseAssignment::Mountain
        } else {
            CreaseAssignment::Valley
        }
    }

    /// ¿Pliega plano el patrón entero según el resolvedor de capas (sin tope)?
    fn oraculo_pliega(cp: &CreasePattern) -> bool {
        match solve_flat_layers(cp, &LayerParams::default().without_cap()) {
            Ok(FlatLayers::Solved(_)) => true,
            Ok(FlatLayers::Unsatisfiable(_)) => false,
            otro => panic!("el oraculo no decide: {otro:?}"),
        }
    }

    /// Tira [0,L]x[0,1] con pliegues verticales; mismo patrón que `strip` de
    /// `engine/tests/mv_assign_test.rs` (copiado: un test de integración no ve `pub(crate)`).
    fn tira(paneles: &[f64], mountain: &[bool]) -> CreasePattern {
        let n = mountain.len();
        let mut xs = vec![0.0];
        for p in paneles {
            xs.push(xs.last().unwrap() + p);
        }
        let vertice = |x: f64, y: f64| Vertex { position: Point2::new(x, y), is_boundary: true };
        let mut vertices: Vec<Vertex> = xs.iter().map(|&x| vertice(x, 0.0)).collect();
        vertices.extend(xs.iter().map(|&x| vertice(x, 1.0)));
        let (b, t) = (|i: usize| i, |i: usize| n + 2 + i);
        let mut creases = Vec::new();
        for i in 0..=n {
            creases.push(arista(b(i), b(i + 1), CreaseAssignment::Border));
            creases.push(arista(t(i), t(i + 1), CreaseAssignment::Border));
        }
        creases.push(arista(b(0), t(0), CreaseAssignment::Border));
        creases.push(arista(b(n + 1), t(n + 1), CreaseAssignment::Border));
        for (i, &m) in mountain.iter().enumerate() {
            creases.push(arista(b(i + 1), t(i + 1), mv(m)));
        }
        let faces =
            (0..=n).map(|i| Face { vertices: vec![b(i), b(i + 1), t(i + 1), t(i)] }).collect();
        CreasePattern { vertices, creases, faces }
    }

    fn mascara(mountain: &[bool]) -> u32 {
        mountain.iter().enumerate().filter(|(_, &m)| m).map(|(i, _)| 1u32 << i).sum()
    }

    #[test]
    fn borde_predicado_contra_oraculo() {
        // Tiras: TODAS las de 1 a 3 pliegues con paneles de longitud 1, 2 o 3 y toda M/V. Una
        // tira es exactamente un problema 1D abierto.
        let mut casos = 0;
        let mut discrepancias = Vec::new();
        for n in 1..=3usize {
            for codigo in 0..3usize.pow(n as u32 + 1) {
                let paneles: Vec<f64> =
                    (0..=n).map(|i| (codigo / 3usize.pow(i as u32) % 3 + 1) as f64).collect();
                for m in 0..(1u32 << n) {
                    let mountain: Vec<bool> = (0..n).map(|i| m & (1 << i) != 0).collect();
                    let predicado = border_assignment_foldable(&paneles, m, TOL);
                    let oraculo = oraculo_pliega(&tira(&paneles, &mountain));
                    casos += 1;
                    if predicado != oraculo {
                        discrepancias.push((paneles.clone(), mountain, predicado, oraculo));
                    }
                }
            }
        }
        assert!(casos > 700, "{casos}");
        assert!(
            discrepancias.is_empty(),
            "{} discrepancias: {discrepancias:?}",
            discrepancias.len()
        );
    }

    /// Unidad angular de los abanicos: 5°.
    const UNIDAD: f64 = PI / 36.0;

    /// Giros con los que se consulta al resolvedor de capas en cada abanico. Uno en (π, 2π):
    /// ahí el arco del papel cae ENTRE los dos bordes en orden polar (`atan2`), y en (0, π)
    /// da la vuelta por ±π; la estrella de borde tiene que leer bien los dos casos.
    const GIROS: [f64; 3] = [0.37, 2.5, 4.4];

    /// Abanico en el vértice de borde (0,0): un pliegue por cada ángulo acumulado de `sectores`
    /// (en unidades) hasta el punto del círculo unidad, y el papel es el polígono inscrito con
    /// vértices en esos puntos (el primero y el último, extremos de un diámetro). Es convexo,
    /// luego estrellado desde el vértice: la plano-plegabilidad del patrón es la del vértice.
    /// Todo se gira `giro` radianes alrededor del vértice: el patrón es el mismo.
    fn abanico(sectores: &[usize], mountain: &[bool], giro: f64) -> CreasePattern {
        let mut cortes = vec![0];
        for s in sectores {
            cortes.push(cortes.last().unwrap() + s);
        }
        assert_eq!(*cortes.last().unwrap(), 36);
        let punto = |u: usize| {
            let a = u as f64 * UNIDAD + giro;
            Point2::new(a.cos(), a.sin())
        };
        // Vértice 0 = el centro del abanico; 1 + k = el punto del corte k.
        let mut vertices = vec![Vertex { position: Point2::new(0.0, 0.0), is_boundary: true }];
        vertices.extend(cortes.iter().map(|&u| Vertex { position: punto(u), is_boundary: true }));
        let n = cortes.len();
        let mut creases = vec![arista(0, 1, CreaseAssignment::Border)];
        for k in 1..n {
            creases.push(arista(k, k + 1, CreaseAssignment::Border));
        }
        creases.push(arista(n, 0, CreaseAssignment::Border));
        for (k, &m) in mountain.iter().enumerate() {
            creases.push(arista(0, k + 2, mv(m)));
        }
        let faces = (1..n).map(|k| Face { vertices: vec![0, k, k + 1] }).collect();
        CreasePattern { vertices, creases, faces }
    }

    /// Papel CUADRADO `[-1,1]x[0,2]` con el vértice del abanico en `(0,0)`, la mitad del lado
    /// de abajo: los sectores suman 36 unidades (180°) y cada pliegue llega al borde del
    /// cuadrado; las dos esquinas de arriba son vértices del contorno. El cuadrado es convexo y
    /// estrellado desde el vértice, así que la plegabilidad es la del vértice. Todo girado `giro`.
    fn abanico_cuadrado(sectores: &[usize], mountain: &[bool], giro: f64) -> CreasePattern {
        let mut cortes = vec![0];
        for s in sectores {
            cortes.push(cortes.last().unwrap() + s);
        }
        assert_eq!(*cortes.last().unwrap(), 36);
        // Punto del borde en la dirección `a` ∈ (0, π) desde (0, 0) (nunca una esquina: las
        // esquinas no caen en múltiplos de 5°).
        let borde = |a: f64| {
            let (c, s) = (a.cos(), a.sin());
            let t = (2.0 / s).min(if c == 0.0 { f64::INFINITY } else { 1.0 / c.abs() });
            (t * c, t * s)
        };
        let ultimo = cortes.len() - 1;
        let mut contorno: Vec<(f64, (f64, f64), Option<usize>)> = cortes
            .iter()
            .enumerate()
            .map(|(k, &u)| {
                let a = u as f64 * UNIDAD;
                let p = match k {
                    0 => (1.0, 0.0),
                    _ if k == ultimo => (-1.0, 0.0),
                    _ => borde(a),
                };
                (a, p, Some(k))
            })
            .collect();
        for (x, y) in [(1.0f64, 2.0f64), (-1.0, 2.0)] {
            contorno.push((y.atan2(x), (x, y), None));
        }
        contorno.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (c, s) = (giro.cos(), giro.sin());
        let girar = |(x, y): (f64, f64)| Point2::new(c * x - s * y, s * x + c * y);
        // Vértice 0 = el centro; 1 + i = el punto i del contorno.
        let mut vertices = vec![Vertex { position: Point2::new(0.0, 0.0), is_boundary: true }];
        let mut de_corte = vec![0; cortes.len()];
        for (i, &(_, p, k)) in contorno.iter().enumerate() {
            vertices.push(Vertex { position: girar(p), is_boundary: true });
            if let Some(k) = k {
                de_corte[k] = i + 1;
            }
        }
        let n = contorno.len();
        let mut creases = vec![arista(0, 1, CreaseAssignment::Border)];
        for i in 1..n {
            creases.push(arista(i, i + 1, CreaseAssignment::Border));
        }
        creases.push(arista(n, 0, CreaseAssignment::Border));
        for (k, &m) in mountain.iter().enumerate() {
            creases.push(arista(0, de_corte[k + 1], mv(m)));
        }
        let faces = (0..ultimo)
            .map(|k| {
                let mut f = vec![0];
                f.extend(de_corte[k]..=de_corte[k + 1]);
                Face { vertices: f }
            })
            .collect();
        CreasePattern { vertices, creases, faces }
    }

    /// Veredicto del resolvedor de capas; `None` = no decide. Un fallo al construir las
    /// restricciones (un par de caras que no es variable) es un grafo de solapamiento roto: el
    /// test FALLA.
    fn oraculo_2d(cp: &CreasePattern) -> Option<bool> {
        match solve_flat_layers(cp, &LayerParams::default().without_cap()) {
            Ok(FlatLayers::Solved(_)) => Some(true),
            Ok(FlatLayers::Unsatisfiable(_)) => Some(false),
            Err(crate::flat_layers::job::LayerError::Constraints(e)) => {
                panic!("restricciones imposibles: {e:?}")
            }
            _ => None,
        }
    }

    /// Reparte 36 unidades en `d + 1` sectores de al menos 1 a partir de pesos al azar.
    fn sectores_de(pesos: &[usize]) -> Vec<usize> {
        let total: usize = pesos.iter().sum();
        let libres = 36 - pesos.len();
        let mut s: Vec<usize> = pesos.iter().map(|p| 1 + p * libres / total).collect();
        let resto = 36 - s.iter().sum::<usize>();
        s[0] += resto;
        s
    }

    /// El resolvedor de capas es invariante por giro en los abanicos que lo destaparon (tarea
    /// 2.0). Antes: `[14,7,3,3,9]` (×5°) con V·M·V·V daba `Solved` sin girar;
    /// `[10,5,5,5,2,2,7]` con V·V·V·M·V·V, `Solved` girado 0,37 y 0,47 rad; y `[7,9,11,9]`
    /// todo valle, `MissingVariable` girado 2,5 rad. La tira equivalente (coordenadas enteras,
    /// exacta) dice que los dos primeros NO pliegan (a mano: tras el crimp del par igual quedan
    /// dos solapas largas con la misma M/V a ambos lados de una corta, y cada una tendría que
    /// atravesar el pliegue de la otra) y que el tercero sí. La causa estaba en el `eps`
    /// adaptativo del overlay: ver `PointsSegmentsBuilder`.
    #[test]
    fn el_oraculo_de_capas_es_invariante_por_giro_en_abanicos() {
        const GIROS_MEDIDOS: [f64; 9] = [0.0, 0.1, 0.37, 0.47, 1.0, 2.4, 2.5, 4.4, 5.9];
        for (sectores, montes, pliega) in [
            (vec![14, 7, 3, 3, 9], vec![false, true, false, false], false),
            (vec![10, 5, 5, 5, 2, 2, 7], vec![false, false, false, true, false, false], false),
            (vec![7, 9, 11, 9], vec![false, false, false], true),
        ] {
            let angulos: Vec<f64> = sectores.iter().map(|&u| u as f64 * UNIDAD).collect();
            let lineal: Vec<f64> = sectores.iter().map(|&u| u as f64).collect();
            assert_eq!(border_assignment_foldable(&angulos, mascara(&montes), TOL), pliega);
            assert_eq!(oraculo_pliega(&tira(&lineal, &montes)), pliega);
            for g in GIROS_MEDIDOS {
                assert_eq!(
                    oraculo_2d(&abanico(&sectores, &montes, g)),
                    Some(pliega),
                    "{sectores:?} {montes:?} girado {g}"
                );
            }
        }
    }

    /// Los cuatro casos mínimos del proptest de abanicos (tarea 2.0b), todos valle sobre el
    /// polígono inscrito, en el giro en que fallaban: el resolvedor de capas salía con
    /// restricciones imposibles (`MissingVariable`: `TacoTaco [2,3,3,4]`, `[0,1,1,2]` dos veces
    /// y `TacoTortilla [1,2,3]`) porque el `eps` adaptativo aceptaba un grafo no fiel (líneas no
    /// colineales en un mismo segmento cerca del vértice; dos segmentos que se cruzan sin punto).
    /// Los grafos se fijan con líneas literales en `flat_layers_overlay_test`; aquí se pide que el
    /// oráculo decida y dé el veredicto de la tira. Los pesos son los que encogió proptest.
    #[test]
    fn el_oraculo_de_capas_decide_en_los_abanicos_de_la_2_0b() {
        for (pesos, giro) in [
            (vec![5, 4, 3, 1, 1, 5], 2.5),
            (vec![3, 1, 1, 3, 4, 4], 2.5),
            (vec![2, 1, 1, 3, 2, 2, 4], 2.5),
            (vec![1, 5, 1, 2, 1, 3], 0.37),
        ] {
            let sectores = sectores_de(&pesos);
            let montes = vec![false; sectores.len() - 1];
            let angulos: Vec<f64> = sectores.iter().map(|&u| u as f64 * UNIDAD).collect();
            let lineal: Vec<f64> = sectores.iter().map(|&u| u as f64).collect();
            let pliega = border_assignment_foldable(&angulos, 0, TOL);
            assert_eq!(oraculo_pliega(&tira(&lineal, &montes)), pliega, "{sectores:?}");
            assert_eq!(
                oraculo_2d(&abanico(&sectores, &montes, giro)),
                Some(pliega),
                "{sectores:?} girado {giro}"
            );
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1024))]

        /// Cada abanico al azar (d <= 6): la estrella leída del patrón da los sectores de
        /// partida; el predicado coincide SIEMPRE con la tira equivalente (exacta) y con el
        /// resolvedor de capas 2D en los tres giros, con papel inscrito y con papel cuadrado,
        /// siempre que este decida (tarea 2.0: antes solo donde el veredicto era estable por
        /// giro). El resolvedor podría no decidir si el abanico plegado tuviera rasgos por
        /// debajo de su `eps` (tarea 2.0: 1 de 24 000 llamadas; tras la 2.0b, 0 de 360 000 y
        /// ese caso decide), pero nunca da OTRO veredicto ni restricciones imposibles.
        #[test]
        fn borde_predicado_contra_oraculo_en_abanicos(
            pesos in proptest::collection::vec(1usize..6, 2..=7),
            m in 0u32..64,
        ) {
            let sectores = sectores_de(&pesos);
            let d = sectores.len() - 1;
            let m = m & ((1 << d) - 1);
            let mountain: Vec<bool> = (0..d).map(|i| m & (1 << i) != 0).collect();
            let mut estrellas = Vec::new();
            for &g in &GIROS {
                let cp = abanico(&sectores, &mountain, g);
                let (ids, montes, abiertos) = border_assignment_star(&cp, 0).expect("estrella");
                prop_assert_eq!(ids.len(), d);
                prop_assert_eq!(&montes, &mountain);
                for (a, &u) in abiertos.iter().zip(&sectores) {
                    prop_assert!(
                        (a - u as f64 * UNIDAD).abs() < 1e-12,
                        "giro {}: {:?} {:?}", g, abiertos, sectores
                    );
                }
                estrellas.push((montes, abiertos));
            }
            let (montes, abiertos) = &estrellas[0];
            let predicado = border_assignment_foldable(abiertos, mascara(montes), TOL);
            let lineal: Vec<f64> = sectores.iter().map(|&u| u as f64).collect();
            prop_assert_eq!(
                predicado,
                oraculo_pliega(&tira(&lineal, &mountain)),
                "tira: sectores {:?} montes {:?}", sectores, mountain
            );
            for &g in &GIROS {
                for (papel, cp) in [
                    ("inscrito", abanico(&sectores, &mountain, g)),
                    ("cuadrado", abanico_cuadrado(&sectores, &mountain, g)),
                ] {
                    if let Some(v) = oraculo_2d(&cp) {
                        prop_assert_eq!(
                            v,
                            predicado,
                            "papel {} girado {}: sectores {:?} montes {:?}",
                            papel, g, sectores, mountain
                        );
                    }
                }
            }
        }
    }
}
