//! Estado dinámico del papel para la simulación física (Fase 8).
//!
//! ADR-0007: modelo **Barra-Bisagra Compliant Proyectado**. Esta subfase (8.0)
//! construye SOLO el estado dinámico sobre la topología que el `CreasePattern`
//! ya define — sin integración ni energías todavía. Los cimientos: posiciones,
//! velocidades, masa por nodo (área dual) y la longitud de referencia de cada
//! barra. Las energías (8.1) y el integrador XPBD (8.2) se apoyan aquí.
//!
//! El modelo barra-bisagra del solver rígido (`bar_hinge`) es IMPLÍCITO: no
//! mantiene una lista de barras, parametriza por ángulos diédricos y reconstruye
//! posiciones por reflexiones. Aquí la topología de barras se DERIVA de las
//! aristas de las caras del CP — la derivación determinista natural —, sin
//! reimplementar geometría.

use crate::ccd::{collision_mesh, first_time_of_impact, CcdParams, CcdResult, CollisionMesh};
use crate::cp::{CreasePattern, VertexId};
use nalgebra::{Point3, Vector3};
use std::collections::BTreeSet;
use thiserror::Error;

/// Barra del modelo: arista no dirigida entre dos nodos con su longitud de
/// reposo (la del estado plano).
///
/// Las barras son las aristas de la TRIANGULACIÓN en abanico de cada cara: el
/// perímetro (creases M/V/Flat y bordes por igual) MÁS las diagonales internas,
/// que son las que impiden que un panel se deforme en rombo sin estirar ningún
/// lado. Una arista compartida por dos caras es UNA sola barra. Los labios de un
/// corte kirigami NO se funden: la cirugía de `planar` (ADR-0003) les da vértices
/// distintos, así que quedan como barras separadas (el papel está separado ahí).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    /// Extremo menor. Invariante: `i < j`.
    pub i: VertexId,
    /// Extremo mayor.
    pub j: VertexId,
    /// Longitud de la barra en el estado plano de referencia.
    pub rest_length: f64,
}

/// Parámetros físicos del material. Se separan del estado para que 8.1 los
/// extienda (rigideces de estiramiento/flexión) sin romper la firma de
/// construcción.
#[derive(Debug, Clone, Copy)]
pub struct PhysicsParams {
    /// Masa por unidad de área del papel (densidad superficial).
    pub surface_density: f64,
}

impl Default for PhysicsParams {
    fn default() -> Self {
        Self {
            surface_density: 1.0,
        }
    }
}

/// Error de construcción. Doctrina del engine: nunca aprobación silenciosa —
/// cada variante nombra la causa estructural.
#[derive(Debug, Error)]
pub enum PhysicsError {
    #[error("vértice fuera de rango: {vertex}")]
    VertexOutOfRange { vertex: VertexId },
    #[error("cara degenerada {face}: menos de 3 vértices")]
    DegenerateFace { face: usize },
    #[error("densidad superficial no finita o no positiva: {value}")]
    InvalidDensity { value: f64 },
}

/// Estado dinámico del papel: posiciones, velocidades, masas nodales y barras.
///
/// El orden de `positions`/`velocities`/`masses` es el de
/// `CreasePattern::vertices`. En reposo las posiciones son el estado plano
/// `(x, y, 0)` y las velocidades son nulas.
#[derive(Debug, Clone)]
pub struct PhysicsState {
    /// Posiciones 3D actuales. En reposo = estado plano `(x, y, 0)`.
    pub positions: Vec<Point3<f64>>,
    /// Velocidades por nodo. En reposo = `0`.
    pub velocities: Vec<Vector3<f64>>,
    /// Masa por nodo, repartida por ÁREA DUAL: cada cara reparte su área a
    /// partes iguales entre sus vértices. La suma = densidad × área total.
    pub masses: Vec<f64>,
    /// Barras del modelo (aristas de cara únicas), ordenadas por `(i, j)`.
    pub bars: Vec<Bar>,
}

impl PhysicsState {
    /// Construye el estado de REPOSO desde el CP: posiciones planas, velocidad
    /// nula, masa por área dual y longitudes de barra de referencia.
    ///
    /// Determinista: barras y masas son función solo del conjunto geométrico y
    /// del orden de caras/vértices del CP (mismo CP → resultado bit a bit
    /// idéntico). No se afirma invariancia bajo permutación de la entrada (la
    /// suma en f64 no es asociativa); esa garantía más fuerte no la pide 8.0.
    pub fn rest_from_pattern(
        cp: &CreasePattern,
        params: &PhysicsParams,
    ) -> Result<Self, PhysicsError> {
        if !params.surface_density.is_finite() || params.surface_density <= 0.0 {
            return Err(PhysicsError::InvalidDensity {
                value: params.surface_density,
            });
        }
        let n = cp.vertices.len();
        for (fi, face) in cp.faces.iter().enumerate() {
            if face.vertices.len() < 3 {
                return Err(PhysicsError::DegenerateFace { face: fi });
            }
            if let Some(&v) = face.vertices.iter().find(|&&v| v >= n) {
                return Err(PhysicsError::VertexOutOfRange { vertex: v });
            }
        }

        // Posiciones de reposo = estado plano (z = 0); velocidad nula.
        let positions: Vec<Point3<f64>> = cp
            .vertices
            .iter()
            .map(|v| Point3::new(v.position.x, v.position.y, 0.0))
            .collect();
        let velocities = vec![Vector3::zeros(); n];

        // Masa por área dual: cada cara reparte su área (shoelace) a partes
        // iguales entre sus vértices. La suma es densidad × área total.
        let mut masses = vec![0.0_f64; n];
        for face in &cp.faces {
            let share =
                params.surface_density * polygon_area(cp, &face.vertices) / face.vertices.len() as f64;
            for &v in &face.vertices {
                masses[v] += share;
            }
        }

        // Barras = aristas de la TRIANGULACIÓN en abanico (perímetro + diagonales
        // internas), únicas y en orden determinista.
        //
        // Las diagonales son lo que hace RÍGIDO el panel. Con solo el perímetro,
        // un cuadrilátero puede deformarse en ROMBO sin estirar ni un lado: las
        // cuatro longitudes se conservan y la energía es cero, así que nada se
        // opone. El papel real no hace eso. La diagonal fija esa libertad, y la
        // bisagra de flexión sobre ella (8.1) impide el doblez fuera del plano:
        // entre las dos, el panel se comporta como una lámina.
        //
        // Se usa la MISMA triangulación en abanico que `hinges_from_pattern`, y
        // no es un detalle: si barras y bisagras discreparan sobre qué diagonal
        // existe, unas rigidizarían una cosa y otras otra.
        let mut edges: BTreeSet<(VertexId, VertexId)> = BTreeSet::new();
        for face in &cp.faces {
            let vs = &face.vertices;
            for t in 1..vs.len().saturating_sub(1) {
                let tri = [vs[0], vs[t], vs[t + 1]];
                for e in 0..3 {
                    let (a, b) = (tri[e], tri[(e + 1) % 3]);
                    if a != b {
                        edges.insert((a.min(b), a.max(b)));
                    }
                }
            }
        }
        let bars: Vec<Bar> = edges
            .into_iter()
            .map(|(i, j)| Bar {
                i,
                j,
                rest_length: (positions[j] - positions[i]).norm(),
            })
            .collect();

        Ok(PhysicsState {
            positions,
            velocities,
            masses,
            bars,
        })
    }

    /// Masa total del papel (suma de las masas nodales).
    pub fn total_mass(&self) -> f64 {
        self.masses.iter().sum()
    }
}

/// Área del polígono de la cara sobre las coordenadas planas del CP (shoelace,
/// en valor absoluto para ser robusta a la orientación CW/CCW). Es el peso que
/// el reparto de masa por área dual distribuye entre los vértices de la cara.
fn polygon_area(cp: &CreasePattern, vertices: &[VertexId]) -> f64 {
    let m = vertices.len();
    let mut a = 0.0;
    for k in 0..m {
        let p = cp.vertices[vertices[k]].position;
        let q = cp.vertices[vertices[(k + 1) % m]].position;
        a += p.x * q.y - q.x * p.y;
    }
    0.5 * a.abs()
}

// ===========================================================================
// 8.1 — Energías discretas y sus gradientes analíticos (ADR-0007)
// ===========================================================================
//
// Dos energías cuadráticas, cada una con gradiente ANALÍTICO (la fuerza es su
// negativo). El gradiente se certifica contra diferencias finitas centrales
// (oráculo independiente); en el estado natural (plano) la fuerza neta es cero;
// y la energía es invariante SE(3) por depender solo de longitudes y ángulos
// diédricos. Sin integración todavía — eso es 8.2.

/// Tipo de bisagra diédrica.
///
/// - `Fold`: una crease Montaña/Valle. En 8.2 se ACTUARÁ su ángulo de reposo
///   hacia `target_angle`; aquí su reposo es el plano (0), como el resto.
/// - `Bending`: rigidez de panel — una diagonal de triangulación (introducida
///   al triangular una cara de >3 lados) o una crease `Flat`. Reposo plano
///   permanente; resiste doblar un panel que debería quedarse recto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HingeKind {
    Fold,
    Bending,
}

/// Bisagra diédrica: una arista compartida `(i, j)` por dos triángulos con
/// ápices `flap_a`, `flap_b`. La energía penaliza `(θ − rest_angle)²`, donde θ
/// es el ángulo diédrico. El signo de θ lo fija el orden de los flaps
/// (determinista, `flap_a < flap_b`); reconciliarlo con la convención valle +
/// / montaña − es trabajo de la ACTUACIÓN (8.2), aquí irrelevante porque el
/// reposo es 0 y la energía es par en θ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hinge {
    pub i: VertexId,
    pub j: VertexId,
    pub flap_a: VertexId,
    pub flap_b: VertexId,
    /// Ángulo diédrico de reposo (0 en el estado plano de referencia).
    pub rest_angle: f64,
    /// Ángulo objetivo del pliegue (de `target_fold_angle` de la crease para
    /// `Fold`; 0 para `Bending`). No lo usa la energía de 8.1 — lo consumirá la
    /// actuación de 8.2.
    pub target_angle: f64,
    pub kind: HingeKind,
}

impl Hinge {
    /// Rigidez de esta bisagra según su tipo.
    pub fn stiffness(&self, mat: &Material) -> f64 {
        match self.kind {
            HingeKind::Fold => mat.k_fold,
            HingeKind::Bending => mat.k_bend,
        }
    }
}

/// Rigideces del material (coeficientes de las energías cuadráticas). El orden
/// natural del papel: las barras muy rígidas (casi inextensible → sostiene la
/// isometría de 8.3), los paneles rígidos, los pliegues blandos.
#[derive(Debug, Clone, Copy)]
pub struct Material {
    pub k_stretch: f64,
    pub k_bend: f64,
    pub k_fold: f64,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            k_stretch: 100.0,
            k_bend: 10.0,
            k_fold: 1.0,
        }
    }
}

/// Extrae las bisagras diédricas del CP: triangula cada cara en abanico y toma
/// cada arista compartida por DOS triángulos como una bisagra de 4 vértices.
///
/// Clasificación: una arista que es una crease Montaña/Valle es `Fold`; una
/// diagonal introducida por la triangulación o una crease `Flat` es `Bending`.
/// Las aristas de borde (un solo triángulo) y los cortes kirigami (labios de
/// vértices distintos) no producen bisagra. El reposo se toma del estado plano
/// (0 para todas). Determinista: caras en orden, aristas por `BTreeMap`, flaps
/// ordenados.
pub fn hinges_from_pattern(cp: &CreasePattern) -> Result<Vec<Hinge>, PhysicsError> {
    let n = cp.vertices.len();
    for (fi, face) in cp.faces.iter().enumerate() {
        if face.vertices.len() < 3 {
            return Err(PhysicsError::DegenerateFace { face: fi });
        }
        if let Some(&v) = face.vertices.iter().find(|&&v| v >= n) {
            return Err(PhysicsError::VertexOutOfRange { vertex: v });
        }
    }

    // Asignación de las creases por par de extremos (para clasificar Fold vs
    // Bending). Solo importan las creases que son plegables o `Flat`.
    use crate::cp::CreaseAssignment;
    let mut assignment_of: std::collections::HashMap<(VertexId, VertexId), CreaseAssignment> =
        std::collections::HashMap::new();
    for c in &cp.creases {
        assignment_of.insert((c.v0.min(c.v1), c.v0.max(c.v1)), c.assignment);
    }
    let target_of = |i: VertexId, j: VertexId| -> f64 {
        cp.creases
            .iter()
            .find(|c| (c.v0.min(c.v1), c.v0.max(c.v1)) == (i.min(j), i.max(j)))
            .map(|c| c.target_fold_angle)
            .unwrap_or(0.0)
    };

    // Triangulación en abanico y recolección de (arista → ápices), GUARDANDO EL
    // SENTIDO en que cada triángulo recorre la arista.
    //
    // Por qué importa el sentido: las caras del CP vienen en orden ANTIHORARIO,
    // así que en una malla bien orientada cada arista interior se recorre en un
    // sentido por un triángulo y en el contrario por el otro. Ese dato es lo que
    // permite decir cuál de los dos ápices está «a la izquierda» de la arista
    // dirigida i→j, y con ello que el SIGNO del ángulo diédrico signifique lo
    // mismo en TODO el patrón. Ordenar los ápices por índice (lo que se hacía
    // antes) da un signo arbitrario por bisagra: sirve mientras el reposo es 0 y
    // la energía es par en θ, pero es inservible en cuanto hay que conducir cada
    // pliegue a un ángulo OBJETIVO con su signo (valle + / montaña −).
    let mut apexes: std::collections::BTreeMap<(VertexId, VertexId), Vec<(VertexId, bool)>> =
        std::collections::BTreeMap::new();
    for face in &cp.faces {
        let v = &face.vertices;
        for t in 1..v.len() - 1 {
            let tri = [v[0], v[t], v[t + 1]];
            for e in 0..3 {
                let (a, b, apex) = (tri[e], tri[(e + 1) % 3], tri[(e + 2) % 3]);
                if a != b {
                    // `forward` = el triángulo recorre la arista de menor a mayor
                    // índice, que es el sentido canónico i→j de la bisagra.
                    apexes.entry((a.min(b), a.max(b))).or_default().push((apex, a < b));
                }
            }
        }
    }

    let flat: Vec<Point3<f64>> = cp
        .vertices
        .iter()
        .map(|v| Point3::new(v.position.x, v.position.y, 0.0))
        .collect();

    let mut hinges = Vec::new();
    for ((i, j), aps) in apexes {
        if aps.len() != 2 {
            continue; // borde (1) o no-manifold (>2): sin bisagra.
        }
        let assignment = assignment_of.get(&(i, j)).copied();
        let kind = match assignment {
            Some(a) if a.is_fold() => HingeKind::Fold,
            Some(CreaseAssignment::Cut) => continue, // corte: papel separado.
            _ => HingeKind::Bending, // diagonal introducida o crease Flat.
        };
        // El ápice del triángulo que recorre i→j queda como `flap_a` (izquierda de
        // la arista dirigida) y el del contrario como `flap_b`. Si ambos vienen en
        // el mismo sentido la malla no está orientada de forma coherente ahí: se
        // cae al orden por índice, que basta para la rigidez pero no promete signo.
        let (flap_a, flap_b) = match (aps[0].1, aps[1].1) {
            (true, false) => (aps[0].0, aps[1].0),
            (false, true) => (aps[1].0, aps[0].0),
            _ => (aps[0].0.min(aps[1].0), aps[0].0.max(aps[1].0)),
        };
        let rest_angle = dihedral_angle(&flat, i, j, flap_a, flap_b);
        let target_angle = if kind == HingeKind::Fold {
            target_of(i, j)
        } else {
            0.0
        };
        hinges.push(Hinge {
            i,
            j,
            flap_a,
            flap_b,
            rest_angle,
            target_angle,
            kind,
        });
    }
    Ok(hinges)
}

/// Ángulo diédrico de la bisagra de arista `(i, j)` con flaps `k`, `l`, sobre
/// unas posiciones 3D. Convención: 0 cuando los dos triángulos son coplanares
/// con normales acordes (estado plano). Robusto vía `atan2`; devuelve 0 si un
/// triángulo degenera (nunca NaN silencioso).
pub fn dihedral_angle(
    positions: &[Point3<f64>],
    i: VertexId,
    j: VertexId,
    k: VertexId,
    l: VertexId,
) -> f64 {
    let e = positions[j] - positions[i];
    let len = e.norm();
    if len == 0.0 {
        return 0.0;
    }
    // Normales con la convención "plano = 0": ambas apuntan al mismo lado
    // cuando el papel está plano (los flaps quedan a lados opuestos de la
    // arista, así que la segunda normal invierte el orden del producto).
    let n_a = e.cross(&(positions[k] - positions[i]));
    let n_b = (positions[l] - positions[i]).cross(&e);
    let cos = n_a.dot(&n_b);
    let sin = n_a.cross(&n_b).dot(&e) / len;
    if cos == 0.0 && sin == 0.0 {
        return 0.0;
    }
    sin.atan2(cos)
}

/// Gradiente del ángulo diédrico respecto de las posiciones de los cuatro
/// vértices `[∇i, ∇j, ∇k, ∇l]` (formulación estándar de Discrete Shells /
/// Bridson). El reparto por los extremos de la arista usa la proyección de cada
/// ápice sobre la recta de la arista, lo que garantiza invariancia por
/// traslación (Σ∇ = 0) por construcción.
fn dihedral_gradient(
    positions: &[Point3<f64>],
    i: VertexId,
    j: VertexId,
    k: VertexId,
    l: VertexId,
) -> [Vector3<f64>; 4] {
    let e = positions[j] - positions[i];
    let len = e.norm();
    let n_a = e.cross(&(positions[k] - positions[i]));
    let n_b = (positions[l] - positions[i]).cross(&e);
    let na2 = n_a.norm_squared();
    let nb2 = n_b.norm_squared();
    if len == 0.0 || na2 == 0.0 || nb2 == 0.0 {
        return [Vector3::zeros(); 4];
    }
    // Magnitud del gradiente del ápice = inversa de su altura sobre la arista:
    // (L / |n|²)·n = (1/altura)·n̂. El SIGNO es NEGATIVO en esta convención de θ:
    // mover el ápice a lo largo de +n̂ DISMINUYE el ángulo diédrico (verificado
    // analíticamente: con la arista en x̂ y el flap a +ŷ, subir el ápice lleva
    // θ = atan2(1, δ) por debajo de π/2). Negar los cuatro componentes preserva
    // la invariancia por traslación (Σ∇ = 0).
    let g_a = n_a * (len / na2);
    let g_b = n_b * (len / nb2);
    // Proyección fraccional de cada ápice sobre la arista (0 en i, 1 en j).
    let l2 = len * len;
    let t_k = (positions[k] - positions[i]).dot(&e) / l2;
    let t_l = (positions[l] - positions[i]).dot(&e) / l2;
    let grad_i = g_a * (1.0 - t_k) + g_b * (1.0 - t_l);
    let grad_j = g_a * t_k + g_b * t_l;
    [grad_i, grad_j, -g_a, -g_b]
}

/// Energía elástica total: estiramiento de barras + flexión/pliegue de
/// bisagras. Ambas cuadráticas alrededor del reposo.
pub fn elastic_energy(state: &PhysicsState, hinges: &[Hinge], mat: &Material) -> f64 {
    let mut energy = 0.0;
    for b in &state.bars {
        let len = (state.positions[b.j] - state.positions[b.i]).norm();
        let d = len - b.rest_length;
        energy += 0.5 * mat.k_stretch * d * d;
    }
    for h in hinges {
        let theta = dihedral_angle(&state.positions, h.i, h.j, h.flap_a, h.flap_b);
        let d = theta - h.rest_angle;
        energy += 0.5 * h.stiffness(mat) * d * d;
    }
    energy
}

/// Gradiente de [`elastic_energy`] respecto de cada posición nodal (la FUERZA
/// interna es su negativo). Analítico; se certifica contra diferencias finitas.
pub fn elastic_gradient(
    state: &PhysicsState,
    hinges: &[Hinge],
    mat: &Material,
) -> Vec<Vector3<f64>> {
    let mut grad = vec![Vector3::zeros(); state.positions.len()];
    for b in &state.bars {
        let d3 = state.positions[b.j] - state.positions[b.i];
        let len = d3.norm();
        if len == 0.0 {
            continue;
        }
        // ∂E/∂x_j = k·(L − L0)·(d3/L); ∂E/∂x_i el opuesto.
        let f = d3 * (mat.k_stretch * (len - b.rest_length) / len);
        grad[b.j] += f;
        grad[b.i] -= f;
    }
    for h in hinges {
        let theta = dihedral_angle(&state.positions, h.i, h.j, h.flap_a, h.flap_b);
        let dtheta = dihedral_gradient(&state.positions, h.i, h.j, h.flap_a, h.flap_b);
        let coeff = h.stiffness(mat) * (theta - h.rest_angle);
        grad[h.i] += dtheta[0] * coeff;
        grad[h.j] += dtheta[1] * coeff;
        grad[h.flap_a] += dtheta[2] * coeff;
        grad[h.flap_b] += dtheta[3] * coeff;
    }
    grad
}

/// Energía CINÉTICA del estado (½·Σ m·|v|²). La energía mecánica total es la
/// suma de esta y [`elastic_energy`].
pub fn kinetic_energy(state: &PhysicsState) -> f64 {
    state
        .masses
        .iter()
        .zip(&state.velocities)
        .map(|(m, v)| 0.5 * m * v.norm_squared())
        .sum()
}

// ===========================================================================
// 8.3 — Desarrollabilidad: el CERTIFICADO (ADR-0007)
// ===========================================================================
//
// El papel es intrínsecamente desarrollable (curvatura gaussiana nula). En
// discreto, la curvatura en un vértice INTERIOR es su DEFECTO ANGULAR
// `2π − Σ αᵢ`, donde αᵢ son los ángulos de las caras incidentes medidos en 3D.
//
// La fuerza que MANTIENE la desarrollabilidad no es nueva: es la métrica rígida
// —las barras casi inextensibles de 8.1/8.2—, porque una deformación que
// conserva todas las longitudes conserva los ángulos de las caras rígidas y,
// con ellos, el defecto angular. Por eso el defecto se usa aquí SOLO como
// CERTIFICADO y criterio de convergencia, NUNCA como fuerza principal: minimizar
// solo el defecto produce superficies aplanables pero arrugadas (Stein et al.,
// "Developability of Triangle Meshes", SIGGRAPH 2018). El certificado ha de
// poder FALLAR: un estiramiento alrededor de un vértice lo delata (defecto ≠ 0).

/// Ángulo en el vértice `v` dentro de una cara: el ángulo 3D entre las dos
/// aristas de la cara incidentes a `v` (hacia el vértice anterior y el siguiente
/// del polígono). `None` si `v` no pertenece a la cara o una arista degenera.
fn face_angle_at(positions: &[Point3<f64>], face: &[VertexId], v: VertexId) -> Option<f64> {
    let m = face.len();
    let pos = face.iter().position(|&w| w == v)?;
    let a = positions[face[(pos + m - 1) % m]] - positions[v];
    let b = positions[face[(pos + 1) % m]] - positions[v];
    let (na, nb) = (a.norm(), b.norm());
    if na == 0.0 || nb == 0.0 {
        return None;
    }
    Some((a.dot(&b) / (na * nb)).clamp(-1.0, 1.0).acos())
}

/// Defecto angular en el vértice `v`: `2π − Σ ángulos de las caras incidentes`
/// (curvatura gaussiana discreta). Es 0 en un vértice interior desarrollable —el
/// papel plano y toda deformación ISOMÉTRICA de él— y distinto de 0 cuando el
/// papel se estira alrededor de `v`.
pub fn angular_defect(positions: &[Point3<f64>], cp: &CreasePattern, v: VertexId) -> f64 {
    use std::f64::consts::TAU;
    let sum: f64 = cp
        .faces
        .iter()
        .filter_map(|f| face_angle_at(positions, &f.vertices, v))
        .sum();
    TAU - sum
}

/// Máximo defecto angular (en valor absoluto) sobre los vértices INTERIORES: el
/// certificado de desarrollabilidad del estado. ~0 en un estado isométrico;
/// crece si el papel se estira. Los vértices de borde se excluyen (su defecto
/// natural no es 2π).
pub fn max_interior_angular_defect(positions: &[Point3<f64>], cp: &CreasePattern) -> f64 {
    cp.interior_vertices()
        .map(|v| angular_defect(positions, cp, v).abs())
        .fold(0.0, f64::max)
}

// ===========================================================================
// 8.2 — Integrador XPBD "small steps" (ADR-0007)
// ===========================================================================
//
// Extended Position-Based Dynamics (Macklin et al. 2016) con subpasos cortos
// (Macklin et al. 2019): cada paso se subdivide en `substeps` subpasos, y cada
// subpaso hace predicción explícita + UNA iteración de proyección de constraints
// (Gauss-Seidel) + actualización de velocidad implícita `v = (x − x_prev)/h`.
//
// Los constraints son los MISMOS de las energías de 8.1: longitud de barra
// (`C = |x_j − x_i| − L0`) y ángulo diédrico (`C = θ − θ_rest`), cada uno con
// COMPLIANCE `α = 1/k` — así la rigidez es independiente del paso de tiempo
// (la ventaja de XPBD sobre PBD). Con una sola iteración por subpaso el
// multiplicador arranca en 0, así que el término `α̃·λ` se anula y el solve es
// directo. Sin fuerzas externas ni damping en 8.2 (llegan después).
//
// Invariantes certificados: el momento lineal total se conserva (cada
// corrección de constraint cumple Σ m·Δx = 0), la energía mecánica no crece
// (estabilidad de small-steps), y un oscilador de una barra reproduce la
// frecuencia analítica √(k/m).

/// Parámetros del integrador.
#[derive(Debug, Clone, Copy)]
pub struct IntegratorParams {
    /// Paso de tiempo del frame.
    pub dt: f64,
    /// Número de subpasos cortos por frame (Macklin "small steps").
    pub substeps: usize,
}

impl Default for IntegratorParams {
    fn default() -> Self {
        Self {
            dt: 1.0 / 60.0,
            substeps: 20,
        }
    }
}

/// Avanza el estado un paso de tiempo con XPBD small-steps.
///
/// `pinned[i] == true` fija el nodo `i` (masa infinita: no se predice ni se
/// mueve, y no actualiza su velocidad). Un `pinned` más corto que el número de
/// nodos trata los índices faltantes como libres; `&[]` = todo libre.
pub fn xpbd_step(
    state: &mut PhysicsState,
    hinges: &[Hinge],
    mat: &Material,
    params: &IntegratorParams,
    pinned: &[bool],
) {
    xpbd_step_scaled(state, hinges, mat, params, pinned, 1.0);
}

/// Como [`xpbd_step`], pero los pliegues buscan `rest_angle · fold_scale` — lo
/// que permite ANIMAR el plegado en vez de saltar al estado final.
#[allow(clippy::too_many_arguments)]
pub fn xpbd_step_scaled(
    state: &mut PhysicsState,
    hinges: &[Hinge],
    mat: &Material,
    params: &IntegratorParams,
    pinned: &[bool],
    fold_scale: f64,
) {
    let inv_mass: Vec<f64> = state
        .masses
        .iter()
        .enumerate()
        .map(|(i, &m)| {
            if pinned.get(i).copied().unwrap_or(false) || m == 0.0 {
                0.0
            } else {
                1.0 / m
            }
        })
        .collect();
    let h = params.dt / params.substeps.max(1) as f64;
    for _ in 0..params.substeps.max(1) {
        xpbd_substep(state, hinges, mat, h, &inv_mass, fold_scale);
    }
}

fn xpbd_substep(
    state: &mut PhysicsState,
    hinges: &[Hinge],
    mat: &Material,
    h: f64,
    inv_mass: &[f64],
    fold_scale: f64,
) {
    let x_prev = state.positions.clone();
    // Predicción explícita (sin fuerzas externas: x_pred = x + h·v).
    for (pos, (vel, &w)) in state
        .positions
        .iter_mut()
        .zip(state.velocities.iter().zip(inv_mass))
    {
        if w != 0.0 {
            *pos += vel * h;
        }
    }
    // Proyección de constraints, UNA iteración Gauss-Seidel, compliance XPBD.
    for b in &state.bars {
        solve_distance(
            &mut state.positions,
            inv_mass,
            b.i,
            b.j,
            b.rest_length,
            1.0 / mat.k_stretch,
            h,
        );
    }
    for hg in hinges {
        let rest = match hg.kind {
            HingeKind::Fold => hg.rest_angle * fold_scale,
            HingeKind::Bending => hg.rest_angle,
        };
        solve_dihedral_to(&mut state.positions, inv_mass, hg, rest, 1.0 / hg.stiffness(mat), h);
    }
    // Actualización de velocidad implícita.
    for (vel, (pos, (prev, &w))) in state
        .velocities
        .iter_mut()
        .zip(state.positions.iter().zip(x_prev.iter().zip(inv_mass)))
    {
        if w != 0.0 {
            *vel = (pos - prev) / h;
        }
    }
}

/// Proyecta un constraint de distancia `C = |x_j − x_i| − rest` con compliance
/// `alpha` (Gauss-Seidel, una iteración). Momentum-preserving: `m_i·Δx_i +
/// m_j·Δx_j = 0`.
fn solve_distance(
    pos: &mut [Point3<f64>],
    w: &[f64],
    i: VertexId,
    j: VertexId,
    rest: f64,
    alpha: f64,
    h: f64,
) {
    let wsum = w[i] + w[j];
    if wsum == 0.0 {
        return;
    }
    let d = pos[j] - pos[i];
    let len = d.norm();
    if len == 0.0 {
        return;
    }
    let n = d / len; // ∇_j C = n, ∇_i C = −n, |∇|² = 1 cada uno.
    let c = len - rest;
    let a_tilde = alpha / (h * h);
    let dlambda = -c / (wsum + a_tilde);
    pos[j] += n * (w[j] * dlambda);
    pos[i] -= n * (w[i] * dlambda);
}

/// Proyecta un constraint diédrico hacia un ángulo de reposo DIRIGIDO `rest`
/// (distinto del propio de la bisagra: lo usa la continuación cuasi-estática).
/// Usa el mismo gradiente analítico que la energía; `Σ ∇C = 0` garantiza que la
/// corrección conserva el momento.
fn solve_dihedral_to(pos: &mut [Point3<f64>], w: &[f64], hg: &Hinge, rest: f64, alpha: f64, h: f64) {
    let idx = [hg.i, hg.j, hg.flap_a, hg.flap_b];
    let theta = dihedral_angle(pos, hg.i, hg.j, hg.flap_a, hg.flap_b);
    let grad = dihedral_gradient(pos, hg.i, hg.j, hg.flap_a, hg.flap_b);
    let mut denom = alpha / (h * h);
    for k in 0..4 {
        denom += w[idx[k]] * grad[k].norm_squared();
    }
    if denom == 0.0 {
        return;
    }
    let dlambda = -(theta - rest) / denom;
    for k in 0..4 {
        let step = grad[k] * (w[idx[k]] * dlambda);
        pos[idx[k]] += step;
    }
}

// ===========================================================================
// 8.4 — Modo cuasi-estático certificado y el LÍMITE RÍGIDO (ADR-0007)
// ===========================================================================
//
// El puente entre la física (posiciones/energía) y el solver rígido de ángulos
// (`bar_hinge_solve`): un solver cuasi-estático que RELAJA a equilibrio por
// proyección de constraints (Gauss-Seidel, sin dinámica), dirigiendo las
// bisagras de pliegue hacia su ángulo objetivo por CONTINUACIÓN desde el plano.
//
// El certificado (DoD) es el LÍMITE RÍGIDO: con compliance → 0 (barras y flexión
// duras) el equilibrio cuasi-estático COINCIDE con la configuración rígida de
// `bar_hinge_solve`. Y, recíprocamente, esa configuración rígida ES un
// equilibrio de fuerzas de la energía elástica cuando el reposo de cada pliegue
// es su ángulo diédrico real. Aquí por fin encaja la reutilización del proyector
// del plan: la proyección a la variedad de constraints es el análogo posicional
// de `project_to_valid_configuration`.

/// Parámetros del solver cuasi-estático.
#[derive(Debug, Clone, Copy)]
pub struct QuasiStaticParams {
    /// Pasos de continuación del ángulo de pliegue desde 0 hasta el objetivo.
    pub continuation_steps: usize,
    /// Iteraciones de proyección de constraints por paso de continuación.
    pub iterations_per_step: usize,
    /// Compliance de barras y flexión (`1/k`). `0.0` = rígido (constraints
    /// duros): el límite que reproduce `bar_hinge_solve`.
    pub compliance: f64,
}

impl Default for QuasiStaticParams {
    fn default() -> Self {
        Self {
            continuation_steps: 100,
            iterations_per_step: 40,
            compliance: 0.0,
        }
    }
}

/// Una barrida de proyección Gauss-Seidel: barras a su longitud de reposo,
/// bisagras a su reposo (los pliegues escalados por `fold_scale` para la
/// continuación). Pesos `w` uniformes = geometría pura (la configuración
/// convergida no depende de la masa cuando los constraints son duros).
fn relax_once(
    pos: &mut [Point3<f64>],
    w: &[f64],
    bars: &[Bar],
    hinges: &[Hinge],
    alpha: f64,
    fold_scale: f64,
) {
    for b in bars {
        solve_distance(pos, w, b.i, b.j, b.rest_length, alpha, 1.0);
    }
    for hg in hinges {
        let rest = match hg.kind {
            HingeKind::Fold => hg.rest_angle * fold_scale,
            HingeKind::Bending => hg.rest_angle,
        };
        solve_dihedral_to(pos, w, hg, rest, alpha, 1.0);
    }
}

/// Resuelve la configuración cuasi-estática plegando desde el plano: el ángulo
/// de reposo de cada bisagra `Fold` se lleva de 0 a `hg.rest_angle` por
/// continuación, relajando a equilibrio en cada paso. Devuelve el estado de
/// equilibrio (velocidades nulas). Con `compliance = 0` es el LÍMITE RÍGIDO.
///
/// El `hg.rest_angle` de cada `Fold` es el ángulo diédrico OBJETIVO en la
/// convención de [`dihedral_angle`]. Derivar ese objetivo de la convención
/// valle+/montaña− de la crease es un mapeo aparte (declarado como límite).
pub fn quasi_static_solve(
    cp: &CreasePattern,
    hinges: &[Hinge],
    params: &QuasiStaticParams,
) -> Result<PhysicsState, PhysicsError> {
    let mut state = PhysicsState::rest_from_pattern(cp, &PhysicsParams::default())?;
    relax_with_continuation(&mut state, hinges, params);
    Ok(state)
}

/// Relaja un estado YA CONSTRUIDO llevando los pliegues de plano a su reposo por
/// continuación. Separado de [`quasi_static_solve`] para poder partir de un
/// estado SEMBRADO (ver [`fold_by_physics`]).
fn relax_with_continuation(
    state: &mut PhysicsState,
    hinges: &[Hinge],
    params: &QuasiStaticParams,
) {
    let w = vec![1.0; state.positions.len()];
    let steps = params.continuation_steps.max(1);
    for s in 1..=steps {
        let fold_scale = s as f64 / steps as f64;
        for _ in 0..params.iterations_per_step.max(1) {
            relax_once(
                &mut state.positions,
                &w,
                &state.bars,
                hinges,
                params.compliance,
                fold_scale,
            );
        }
    }
}

// ===========================================================================
// 8.6 — Respuesta de contacto y arrastre protegido por CCD (ADR-0007)
// ===========================================================================
//
// Un paso propuesto (del integrador o de un arrastre) se ACEPTA solo hasta donde
// la CCD garantiza que no hay penetración. El arrastre del usuario nunca mueve
// un vértice libremente: se propone un objetivo y la CCD decide cuánto del
// trayecto es seguro (principio 3 del proyecto, ahora también frente a
// autocolisión). Respuesta de contacto v1: parada inelástica (sin restitución
// ni fricción); el impulso normal por descomposición y la fricción quedan para
// una versión posterior, declarado.

/// Qué pasó con un paso protegido por CCD.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StepOutcome {
    /// El paso completo era seguro: se aceptó entero.
    Full,
    /// Colisión en el trayecto: se avanzó solo hasta `toi` (con el margen de
    /// seguridad) y se detuvo el movimiento (parada inelástica).
    Partial { toi: f64 },
    /// La CCD no pudo garantizar seguridad (presupuesto agotado): la geometría
    /// queda INTACTA (mismo contrato que el editor: nunca un estado dudoso).
    Rejected,
}

/// Avanza el estado hacia `proposed` solo hasta donde la CCD lo garantiza
/// seguro. `safety ∈ (0,1]` es la fracción del `toi` que realmente se recorre
/// (un margen bajo el contacto). Nunca deja el papel en un estado penetrado ni
/// dudoso.
pub fn advance_with_ccd(
    state: &mut PhysicsState,
    mesh: &CollisionMesh,
    proposed: &[Point3<f64>],
    params: &CcdParams,
    safety: f64,
) -> StepOutcome {
    match first_time_of_impact(mesh, &state.positions, proposed, params) {
        CcdResult::Safe => {
            state.positions = proposed.to_vec();
            StepOutcome::Full
        }
        CcdResult::Collision { toi } => {
            let t = (toi * safety).clamp(0.0, 1.0);
            let old = state.positions.clone();
            for (pos, (o, p)) in state.positions.iter_mut().zip(old.iter().zip(proposed)) {
                *pos = o + (p - o) * t;
            }
            // Parada inelástica: se anula la velocidad (respuesta de contacto v1).
            for v in state.velocities.iter_mut() {
                *v = Vector3::zeros();
            }
            StepOutcome::Partial { toi }
        }
        CcdResult::Indeterminate => StepOutcome::Rejected,
    }
}

/// Resultado de un arrastre: qué pasó con el paso y cuánto quedó del objetivo.
#[derive(Debug, Clone, Copy)]
pub struct DragResult {
    pub outcome: StepOutcome,
    /// Distancia entre la posición FINAL del vértice arrastrado y el objetivo
    /// (0 si lo alcanzó; > 0 si la CCD lo frenó antes o rechazó el paso).
    pub residual: f64,
}

/// Arrastra `vertex` hacia `target`, protegiendo el trayecto con CCD: el vértice
/// nunca atraviesa el papel. Si el objetivo no es alcanzable de forma segura, se
/// avanza lo que se pueda (o se rechaza), y el `residual` reporta lo que faltó.
///
/// v1: arrastra el vértice dirigido (los demás fijos). El arrastre con
/// PROYECCIÓN del papel entero al espacio factible (que el papel "siga" al
/// vértice, reusando `quasi_static_solve`) es un refinamiento declarado.
pub fn drag_vertex(
    state: &mut PhysicsState,
    mesh: &CollisionMesh,
    vertex: VertexId,
    target: Point3<f64>,
    params: &CcdParams,
    safety: f64,
) -> DragResult {
    let mut proposed = state.positions.clone();
    proposed[vertex] = target;
    let outcome = advance_with_ccd(state, mesh, &proposed, params, safety);
    let residual = (state.positions[vertex] - target).norm();
    DragResult { outcome, residual }
}

// ===========================================================================
// 8.7 (parte 1) — Sesión de simulación PURA (ADR-0007)
// ===========================================================================
//
// El bucle de simulación completo, sin Bevy: ata el estado dinámico, las
// bisagras, la malla de colisión, el material y el integrador. Cada `step`
// integra XPBD y PROTEGE el resultado contra autocolisión con CCD, respetando
// el presupuesto (subpasos por frame). El cliente (8.7 parte 2) solo mantiene
// una `PhysicsSession` y renderiza sus posiciones — Bevy adapta, no calcula.

/// Sesión de simulación física: todo el estado necesario para avanzar el papel.
#[derive(Debug, Clone)]
pub struct PhysicsSession {
    pub state: PhysicsState,
    pub hinges: Vec<Hinge>,
    pub mesh: CollisionMesh,
    pub material: Material,
    pub integrator: IntegratorParams,
    pub ccd: CcdParams,
    /// Fracción del `toi` que se recorre al frenar por contacto (`< 1`).
    pub safety: f64,
    /// Nodos fijos (masa infinita). Vacío = todo libre.
    pub pinned: Vec<bool>,
    /// Progreso del plegado en `[0, 1]`: los pliegues buscan `rest_angle ·
    /// fold_progress`. En 1 el papel está en su forma objetivo.
    pub fold_progress: f64,
    /// Cuánto avanza `fold_progress` por segundo. `0` = MANUAL: el progreso solo
    /// cambia si alguien lo fija (la rueda).
    pub fold_rate: f64,
    /// Pasos de relajación pendientes tras cambiar el plegado a mano. Sin esto,
    /// mover la rueda no haría nada: las velocidades son ~0 y la sesión se
    /// consideraría «quieta» antes de haber adoptado la forma nueva.
    pub pending_relax: u32,
}

impl PhysicsSession {
    /// Construye la sesión en reposo (plano) desde un CP.
    pub fn from_pattern(
        cp: &CreasePattern,
        params: &PhysicsParams,
        material: Material,
    ) -> Result<Self, PhysicsError> {
        Ok(PhysicsSession {
            state: PhysicsState::rest_from_pattern(cp, params)?,
            hinges: hinges_from_pattern(cp)?,
            mesh: collision_mesh(cp),
            material,
            integrator: IntegratorParams::default(),
            ccd: CcdParams::default(),
            safety: 0.9,
            pinned: Vec::new(),
            fold_progress: 1.0,
            fold_rate: 0.0,
            pending_relax: 0,
        })
    }

    /// Sesión LISTA PARA PLEGAR: entra plana, con los ángulos objetivo ya
    /// puestos como reposo de las bisagras, y el plegado a cero.
    ///
    /// No se pliega sola: `fold_progress` lo conduce el usuario con la rueda —
    /// el equivalente a recorrer la trayectoria rígida— y la animación
    /// automática se pide aparte ([`Self::set_fold_rate`]). Es lo mismo que hace
    /// el visor rígido: el modelo se muestra, y plegarlo es cosa tuya.
    ///
    /// Es el camino para patrones sin trayectoria rígida 1-GDL: lo que
    /// `bar_hinge_solve` no puede certificar, esto lo pliega de forma
    /// aproximada — y el nombre lo dice.
    pub fn folded_from_pattern(
        cp: &CreasePattern,
        params: &PhysicsParams,
        material: Material,
    ) -> Result<Self, PhysicsError> {
        let mut session = Self::from_pattern(cp, params, material)?;
        for h in session.hinges.iter_mut() {
            if h.kind == HingeKind::Fold {
                h.rest_angle = h.target_angle;
            }
        }
        // Arranca PLANO (sembrado para salir de la bifurcación) y con el
        // progreso a cero: el papel se DOBLA a la vista en vez de aparecer ya
        // doblado. `fold` fija cuántos pasos de continuación equivalen al
        // recorrido completo, de donde sale el ritmo.
        seed_out_of_plane(&mut session.state, &session.hinges);
        session.fold_progress = 0.0;
        // MANUAL por defecto: el papel entra PLANO y quien pliega es el usuario
        // (la rueda). La animación es una acción aparte, que se pide.
        session.fold_rate = 0.0;
        Ok(session)
    }

    /// Avanza un frame: integra XPBD sobre una copia y ACEPTA el resultado solo
    /// hasta donde la CCD lo garantiza sin autopenetración. En `Full` adopta las
    /// velocidades integradas; en `Partial` la parada inelástica ya las anuló;
    /// en `Rejected` el estado queda intacto.
    pub fn step(&mut self) -> StepOutcome {
        // El plegado AVANZA con el tiempo: los pliegues persiguen
        // `rest_angle · fold_progress`, así que el papel se ve doblarse en vez
        // de aparecer ya doblado. Con `fold_rate = 0` el progreso no cambia y el
        // comportamiento es el de siempre.
        if self.fold_rate > 0.0 {
            self.fold_progress =
                (self.fold_progress + self.fold_rate * self.integrator.dt).min(1.0);
            if self.fold_progress < 1.0 {
                // Mientras la animación avanza, el presupuesto se renueva: la
                // forma objetivo cambia en cada paso.
                self.pending_relax = RELAX_STEPS_AFTER_CHANGE;
            }
        }
        self.pending_relax = self.pending_relax.saturating_sub(1);
        let mut proposed = self.state.clone();
        xpbd_step_scaled(
            &mut proposed,
            &self.hinges,
            &self.material,
            &self.integrator,
            &self.pinned,
            self.fold_progress,
        );
        let outcome = advance_with_ccd(
            &mut self.state,
            &self.mesh,
            &proposed.positions,
            &self.ccd,
            self.safety,
        );
        if outcome == StepOutcome::Full {
            self.state.velocities = proposed.velocities;
        }
        outcome
    }

    /// ¿El plegado TERMINÓ y el papel está quieto? Cuando esto es cierto no hay
    /// nada que integrar: seguir simulando solo gasta ciclos y deja el modelo
    /// temblando bajo el cursor, cuando lo que el usuario quiere es INSPECCIONARLO.
    pub fn is_settled(&self) -> bool {
        // Animando y aún sin llegar al final: hay recorrido por delante.
        if self.is_animating() && self.fold_progress < 1.0 {
            return false;
        }
        // PRESUPUESTO AGOTADO = se para, converja o no. Es la garantía de
        // TERMINACIÓN, y no es un detalle: si la asignación M/V es imposible
        // —4M/4V viola Maekawa, así que NINGUNA forma satisface esos ángulos—
        // las restricciones se contradicen y el papel no deja nunca de moverse.
        // Sin cota, eso se ve como una animación infinita que no responde al
        // control, que es exactamente lo que NO debe hacer una herramienta.
        if self.pending_relax == 0 {
            return true;
        }
        // Medida RELATIVA: cuánto se movería el papel en un paso comparado con
        // su propia geometría. La energía cinética no sirve como umbral fijo —
        // depende de la masa, del paso de tiempo y del tamaño del papel, así que
        // un número absoluto vale para una hoja y no para la siguiente.
        let scale = self
            .state
            .bars
            .iter()
            .map(|b| b.rest_length)
            .fold(f64::INFINITY, f64::min);
        if !scale.is_finite() || scale <= 0.0 {
            return true;
        }
        let max_speed = self
            .state
            .velocities
            .iter()
            .map(|v| v.norm())
            .fold(0.0, f64::max);
        max_speed * self.integrator.dt < scale * SETTLED_MOTION_RATIO
    }

    /// ¿Se agotó el presupuesto sin que el papel llegara a quedarse quieto? Es
    /// la señal de que la asignación M/V pide una forma que no existe.
    pub fn gave_up_relaxing(&self) -> bool {
        self.pending_relax == 0 && !self.motion_is_negligible()
    }

    /// Movimiento por paso despreciable frente al tamaño del papel.
    fn motion_is_negligible(&self) -> bool {
        let scale = self
            .state
            .bars
            .iter()
            .map(|b| b.rest_length)
            .fold(f64::INFINITY, f64::min);
        if !scale.is_finite() || scale <= 0.0 {
            return true;
        }
        let max_speed = self
            .state
            .velocities
            .iter()
            .map(|v| v.norm())
            .fold(0.0, f64::max);
        max_speed * self.integrator.dt < scale * SETTLED_MOTION_RATIO
    }

    /// Fija el plegado a una fracción concreta `[0, 1]` y detiene el avance
    /// automático: es el control MANUAL (la rueda), análogo a la posición
    /// fraccional sobre la trayectoria rígida.
    pub fn set_fold_progress(&mut self, progress: f64) {
        self.fold_progress = progress.clamp(0.0, 1.0);
        self.fold_rate = 0.0;
        self.pending_relax = RELAX_STEPS_AFTER_CHANGE;
    }

    /// Arranca o detiene la ANIMACIÓN del plegado. `true` la pone en marcha
    /// desde donde esté; `false` la detiene y deja el control a la rueda.
    pub fn set_animating(&mut self, animating: bool) {
        self.fold_rate = if animating { FOLD_RATE_PER_SECOND } else { 0.0 };
        if animating {
            self.pending_relax = RELAX_STEPS_AFTER_CHANGE;
        }
    }

    /// ¿La animación automática está en marcha?
    pub fn is_animating(&self) -> bool {
        self.fold_rate > 0.0
    }

    /// Posiciones actuales para el render.
    pub fn positions(&self) -> &[Point3<f64>] {
        &self.state.positions
    }
}

// ===========================================================================
// 8.9 — Plegado POR FÍSICA de patrones no rígidos (ADR-0007)
// ===========================================================================
//
// El solver `bar_hinge` certifica trayectorias RÍGIDAS de 1 grado de libertad —
// la disciplina del origami rígido (paneles duros y bisagras). El origami
// COMPLEJO de diseño (Lang) no es rígidamente plegable: no tiene trayectoria
// 1-GDL y exigírsela lo rechaza sin que haya nada malo en el patrón.
//
// Este camino pliega por RELAJACIÓN: conduce cada crease hacia su
// `target_fold_angle` con las energías de 8.1 y el solver cuasi-estático de 8.4,
// sin exigir 1 GDL. Es el enfoque del Origami Simulator de Ghassaei.
//
// El NOMBRE es el contrato, como siempre en este motor: esto es
// `fold_by_physics`, no `fold`. Devuelve una configuración RELAJADA, no un
// estado certificado: el resultado es aproximado (el solver puede quedarse en un
// mínimo local) y no promete ausencia de autointersección. Lo que sí garantiza
// es que la geometría es coherente — misma métrica del papel, mismo certificado
// de desarrollabilidad de 8.3 disponible para medirla.

/// Pliega el patrón por relajación física hasta los `target_fold_angle` de sus
/// creases, SIN exigir plegado rígido de 1 GDL.
///
/// El signo del objetivo sigue el convenio del CP (valle +, montaña −) y se
/// apoya en que los flaps de cada bisagra vienen ORIENTADOS (ver
/// [`hinges_from_pattern`]): sin eso el signo no significaría lo mismo en dos
/// bisagras distintas.
pub fn fold_by_physics(
    cp: &CreasePattern,
    params: &QuasiStaticParams,
) -> Result<PhysicsState, PhysicsError> {
    let mut hinges = hinges_from_pattern(cp)?;
    for h in hinges.iter_mut() {
        if h.kind == HingeKind::Fold {
            h.rest_angle = h.target_angle;
        }
    }
    let mut state = PhysicsState::rest_from_pattern(cp, &PhysicsParams::default())?;
    seed_out_of_plane(&mut state, &hinges);
    relax_with_continuation(&mut state, &hinges, params);
    Ok(state)
}

/// Amplitud de la siembra, como fracción de la barra más corta: lo justo para
/// romper la planaridad sin distorsionar el papel.
const SEED_RATIO: f64 = 0.01;

/// Ritmo del plegado animado: fracción del recorrido por segundo. ~1.4 s de
/// plano a forma final — suficiente para leer QUÉ se está doblando sin que se
/// haga lento.
const FOLD_RATE_PER_SECOND: f64 = 0.7;

/// Pasos de relajación tras cambiar el plegado a mano: lo que tarda el papel en
/// adoptar la forma nueva antes de poder declararse quieto.
const RELAX_STEPS_AFTER_CHANGE: u32 = 90;

/// Movimiento por paso —como fracción de la barra más corta— por debajo del
/// cual el papel se considera QUIETO.
const SETTLED_MOTION_RATIO: f64 = 1e-4;

/// Saca el papel del plano lo justo para que la relajación tenga por dónde
/// empezar.
///
/// El estado plano es un punto de BIFURCACIÓN: todas las fuerzas viven en el
/// plano y una configuración perfectamente simétrica se queda ahí para siempre,
/// por mucho que se conduzcan los ángulos de reposo. `bar_hinge` resuelve lo
/// mismo con su `SEED_FOLD`; aquí la siembra es POSICIONAL y sigue el signo del
/// objetivo: en cada bisagra, el flap de la izquierda sube y el de la derecha
/// baja (o al revés en montaña), que es hacia donde ese pliegue quiere ir. Así la
/// rama elegida es la que pide la asignación M/V, no una al azar.
fn seed_out_of_plane(state: &mut PhysicsState, hinges: &[Hinge]) {
    let shortest = state
        .bars
        .iter()
        .map(|b| b.rest_length)
        .fold(f64::INFINITY, f64::min);
    if !shortest.is_finite() || shortest <= 0.0 {
        return;
    }
    let amp = shortest * SEED_RATIO;
    for h in hinges {
        if h.kind != HingeKind::Fold {
            continue;
        }
        let dir = if h.target_angle >= 0.0 { 1.0 } else { -1.0 };
        // FUERA DEL PLANO es Z: en coordenadas del engine el papel vive en XY
        // (`rest_from_pattern` lo construye con z = 0) y el plegado sale por Z.
        state.positions[h.flap_a].coords.z += amp * dir;
        state.positions[h.flap_b].coords.z -= amp * dir;
    }
}
