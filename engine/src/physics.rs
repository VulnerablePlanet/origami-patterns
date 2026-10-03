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

use crate::ccd::{
    active_contacts, collision_mesh, first_time_of_impact, self_intersects, CcdParams, CcdResult,
    CollisionMesh, Contact, ContactKind,
};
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
        Self { surface_density: 1.0 }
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
            return Err(PhysicsError::InvalidDensity { value: params.surface_density });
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
        let positions: Vec<Point3<f64>> =
            cp.vertices.iter().map(|v| Point3::new(v.position.x, v.position.y, 0.0)).collect();
        let velocities = vec![Vector3::zeros(); n];

        // Masa por área dual: cada cara reparte su área (shoelace) a partes
        // iguales entre sus vértices. La suma es densidad × área total.
        let mut masses = vec![0.0_f64; n];
        for face in &cp.faces {
            let share = params.surface_density * polygon_area(cp, &face.vertices)
                / face.vertices.len() as f64;
            for &v in &face.vertices {
                masses[v] += share;
            }
        }

        // Barras = aristas de la TRIANGULACIÓN de cada cara (perímetro + diagonales
        // internas), únicas y en orden determinista.
        //
        // Las diagonales son lo que hace RÍGIDO el panel. Con solo el perímetro,
        // un cuadrilátero puede deformarse en ROMBO sin estirar ni un lado: las
        // cuatro longitudes se conservan y la energía es cero, así que nada se
        // opone. El papel real no hace eso. La diagonal fija esa libertad, y la
        // bisagra de flexión sobre ella (8.1) impide el doblez fuera del plano:
        // entre las dos, el panel se comporta como una lámina.
        //
        // Se usa la MISMA triangulación que `hinges_from_pattern` y la malla de
        // colisión (`CreasePattern::triangulate_face`), y
        // no es un detalle: si barras y bisagras discreparan sobre qué diagonal
        // existe, unas rigidizarían una cosa y otras otra.
        let mut edges: BTreeSet<(VertexId, VertexId)> = BTreeSet::new();
        for face in &cp.faces {
            for tri in cp.triangulate_face(&face.vertices) {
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
            .map(|(i, j)| Bar { i, j, rest_length: (positions[j] - positions[i]).norm() })
            .collect();

        Ok(PhysicsState { positions, velocities, masses, bars })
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
/// ápices `flap_a`, `flap_b`.
///
/// El signo del ángulo diédrico lo fija el ORDEN de los flaps, y ese orden es
/// parte del contrato: `flap_a` a la derecha de la arista dirigida `i→j` en el
/// papel plano, `flap_b` a la izquierda. Con ese orden, un VALLE mide POSITIVO
/// — el mismo convenio que usa `planar` para la asignación.
///
/// Aquí decía que reconciliar el signo con el convenio valle+/montaña− era
/// «trabajo de la actuación, aquí irrelevante porque el reposo es 0 y la energía
/// es par en θ». Eso fue cierto mientras el reposo valió siempre cero. Dejó de
/// serlo cuando `folded_from_pattern` pasó a poner `rest_angle = target_angle` y
/// el empuje del plegado a usar su SIGNO: desde entonces un orden de flaps
/// arbitrario dobla la crease al revés de como se dibujó.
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
        Self { k_stretch: 100.0, k_bend: 10.0, k_fold: 1.0 }
    }
}

/// Longitud característica a la que están dichas las constantes de [`Material`]:
/// un papel cuya barra media mide esto se simula con los valores tal cual.
///
/// Uno, y sale de una medición, no de la comodidad del número. Barriendo la
/// escala de dos patrones y midiendo cuánto cierra el pliegue más cerrado contra
/// cuánto se estira la peor barra:
///
/// | barra media | cierre | estiramiento |
/// |-------------|--------|--------------|
/// | 0.12        | 50 %   | **50.8 %**   |
/// | 0.33        | 50 %   | 19.7 %       |
/// | **0.82**    | **82 %** | **8.7 %**  |
/// | **1.07**    | **100 %** | **8.6 %** |
/// | 2.06        | 40 %   | 4.1 %        |
/// | 2.88        | **27 %** | 2.8 %      |
///
/// Por debajo el papel se DESGARRA; por encima deja de DOBLAR. El punto bueno
/// está en 0.8–1.2 y los dos patrones coinciden.
pub const CANONICAL_PAPER_LENGTH: f64 = 1.0;

/// Grosor del papel como fracción de su longitud característica.
///
/// Un folio real mide 0.1 mm sobre 210 mm de lado: 5e-4. Se toma **1e-3**, el
/// doble, que es el margen que el solver necesita para corregir con pasos
/// finitos antes de que la CCD tenga que frenar.
///
/// # El 4e-3 con el que nació esto, y lo que costaba
///
/// Empezó en 4e-3 «con margen». El margen se paga en el sitio donde más duele:
/// en el plegado completo las capas se apilan, y cada una separada ocho veces el
/// grosor de un folio impide cerrar los pliegues. El papel obedece estirándose.
/// Medido al bajarlo a 1e-3, con la segunda pasada de barras puesta:
///
/// | patrón        | 4e-3    | **1e-3** | penetraciones |
/// |---------------|---------|----------|---------------|
/// | waterbomb 1×1 | 0.96 %  | **0.30 %** | 0           |
/// | waterbomb 2×2 | 9.00 %  | **2.42 %** | 0           |
/// | waterbomb 3×3 | 15.20 % | **7.28 %** | 0           |
///
/// # Por qué no se baja más
///
/// Porque 5e-4 —el folio literal— **reintroduce las penetraciones**: una en
/// `non_rigid` y dos en el waterbomb 3×3. El margen que la CCD necesita deja de
/// caber. Es el suelo, y está medido, no estimado.
const PAPER_THICKNESS_RATIO: f64 = 1e-3;

/// Umbral de contacto de la CCD como fracción de la longitud característica.
///
/// Va POR DEBAJO del grosor ([`PAPER_THICKNESS_RATIO`]), y esa jerarquía es la
/// decisión de diseño: **el contacto lo resuelve el constraint, la CCD es la red
/// de seguridad**. Si los dos umbrales coincidieran, las capas se quedarían
/// posadas justo sobre el umbral de la CCD y ésta devolvería `toi = 0` en todo
/// paso — el papel congelado. Con la CCD a la cuarta parte del grosor, el
/// constraint mantiene las capas a 4·g y la CCD solo interviene cuando algo se
/// le escapa.
///
/// El factor 4 se conserva al mover el grosor: bajarlo sin bajar esto rompería
/// la jerarquía, y es la jerarquía —no los valores— lo que hace que las dos
/// piezas convivan.
const CCD_CONTACT_RATIO: f64 = 2.5e-4;

/// Grosor del papel para un papel cuya barra media mide `l`.
///
/// Escala con el papel por el mismo motivo que [`Material::for_paper_of_size`]:
/// sin esto, el mismo dibujo hecho grande y hecho pequeño contactaría distinto.
pub fn contact_thickness_for(l: f64) -> f64 {
    if !l.is_finite() || l <= 0.0 {
        return PAPER_THICKNESS_RATIO * CANONICAL_PAPER_LENGTH;
    }
    PAPER_THICKNESS_RATIO * l
}

/// Umbral de contacto de la CCD para un papel cuya barra media mide `l`.
pub fn ccd_contact_gap_for(l: f64) -> f64 {
    if !l.is_finite() || l <= 0.0 {
        return CCD_CONTACT_RATIO * CANONICAL_PAPER_LENGTH;
    }
    CCD_CONTACT_RATIO * l
}

impl Material {
    /// Las mismas constantes, dichas para un papel cuya barra media mide `l`.
    ///
    /// # Por qué esto hace falta, que es lo importante
    ///
    /// Sin esto, **el mismo dibujo plegaba distinto según su tamaño**. Medido
    /// sobre un waterbomb 3×3: con celda 0.1 el papel se estiraba un 50.8 % y
    /// con celda 3.5 se quedaba sin doblar (27 % de cierre). Mismo patrón, misma
    /// topología, solo cambia la escala — y como el tamaño del papel lo pone
    /// quien dibuja, eso es un fallo que aparece sin que nadie lo provoque.
    ///
    /// La causa está en las UNIDADES. En el denominador de XPBD cada constraint
    /// compite entre su compliance `α/h²` y su término geométrico `Σ w·|∇C|²`:
    ///
    /// - El gradiente de una BARRA es adimensional, y las masas van con `ρL²`,
    ///   así que su término geométrico va con `L⁻²`.
    /// - El de un ÁNGULO DIEDRO tiene unidades de `1/longitud`, así que el suyo
    ///   va con `L⁻⁴`.
    ///
    /// Dos potencias distintas: al encoger el papel el pliegue se vuelve
    /// relativamente MUCHO más rígido que la barra, y acaba ganándole a la
    /// isometría — justo al revés de lo que este motor declara. Al agrandarlo
    /// pasa lo contrario y el pliegue se vuelve tan blando que no dobla.
    ///
    /// Igualar las potencias es toda la corrección: `k_stretch` con `L²` y
    /// `k_fold`/`k_bend` con `L⁴`. Y no es un ajuste afortunado sino la cuenta
    /// saliendo — medido sobre el waterbomb 3×3, de `L = 0.12` a `L = 2.88` (un
    /// rango de 24×) el resultado pasa a ser IDÉNTICO en todas las escalas:
    /// 99 % de cierre y 8.51 % de estiramiento, siempre.
    ///
    /// # Lo que NO corrige
    ///
    /// El 8.5 % de estiramiento que queda: es lo que hay a la escala canónica, y
    /// viene de que el empuje del plegado pide ángulos que la geometría no
    /// siempre admite (ver [`directed_fold_target`]). Esto iguala las escalas,
    /// no arregla aquello.
    pub fn for_paper_of_size(self, l: f64) -> Material {
        if !l.is_finite() || l <= 0.0 {
            return self;
        }
        let r = l / CANONICAL_PAPER_LENGTH;
        let (r2, r4) = (r * r, r * r * r * r);
        Material {
            k_stretch: self.k_stretch * r2,
            k_bend: self.k_bend * r4,
            k_fold: self.k_fold * r4,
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
        for tri in cp.triangulate_face(&face.vertices) {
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

    let flat: Vec<Point3<f64>> =
        cp.vertices.iter().map(|v| Point3::new(v.position.x, v.position.y, 0.0)).collect();

    let mut hinges = Vec::new();
    for ((i, j), aps) in apexes {
        if aps.len() != 2 {
            continue; // borde (1) o no-manifold (>2): sin bisagra.
        }
        let assignment = assignment_of.get(&(i, j)).copied();
        let kind = match assignment {
            Some(a) if a.is_fold() => HingeKind::Fold,
            Some(CreaseAssignment::Cut) => continue, // corte: papel separado.
            _ => HingeKind::Bending,                 // diagonal introducida o crease Flat.
        };
        // Los flaps se ordenan por su LADO en el papel plano: `flap_a` a la
        // derecha de la arista dirigida i→j, `flap_b` a la izquierda. Ver
        // [`hinges_from_pattern`] para por qué ese orden y no otro.
        let e = cp.vertices[j].position - cp.vertices[i].position;
        let lado = |f: VertexId| {
            let d = cp.vertices[f].position - cp.vertices[i].position;
            e.x * d.y - e.y * d.x
        };
        let (l0, l1) = (lado(aps[0].0), lado(aps[1].0));
        let (flap_a, flap_b) = if l0 < l1 {
            (aps[0].0, aps[1].0)
        } else if l1 < l0 {
            (aps[1].0, aps[0].0)
        } else {
            // Ambos ápices sobre la recta de la arista: geometría degenerada, no
            // hay lado que consultar. Orden por índice, determinista, sin
            // promesa de signo — que en un caso así tampoco significa nada.
            (aps[0].0.min(aps[1].0), aps[0].0.max(aps[1].0))
        };
        let rest_angle = dihedral_angle(&flat, i, j, flap_a, flap_b);
        let target_angle = if kind == HingeKind::Fold { target_of(i, j) } else { 0.0 };
        hinges.push(Hinge { i, j, flap_a, flap_b, rest_angle, target_angle, kind });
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

/// Distancia a ±π (rad) por debajo de la cual un diedro cuenta como «pliegue
/// cerrado». MEDIDO (perfil `ci`, anclas NEB del waterbomb): el ruido del ancla
/// construida a ±π exactos es ≤ 8.9e-16 (3×3) / 2.2e-15 (6×6), y con él `atan2`
/// reparte los signos al azar (13 de 48 pliegues con el signo contrario); en
/// cambio los cierres FÍSICOS reales (XPBD, imágenes interiores de la banda)
/// quedan a ≥ 3.2e-4 de π. Hueco de 11 décadas: 1e-9 deja 5-6 a cada lado. Un
/// umbral grande (se barajó 0.14) enmascararía como «cerrado» un pliegue
/// cerrado AL REVÉS, que es justo el error que la métrica debe ver.
pub const FOLD_CLOSED_EPS: f64 = 1e-9;

/// Devuelve `theta` orientado hacia `sign` cuando está a menos de
/// [`FOLD_CLOSED_EPS`] de ±π: ahí el signo de `atan2` es ruido (±π son el mismo
/// ángulo) y lo que importa es el lado hacia el que el pliegue se cierra, que
/// es el de su objetivo. Con `sign == 0` o lejos de ±π es la identidad. Única
/// implementación del criterio «cerca de ±π»; no la usa el XPBD.
pub fn dihedral_toward(theta: f64, sign: f64) -> f64 {
    if sign != 0.0 && theta.abs() >= std::f64::consts::PI - FOLD_CLOSED_EPS {
        sign.signum() * theta.abs()
    } else {
        theta
    }
}

/// Gradiente del ángulo diédrico respecto de las posiciones de los cuatro
/// vértices `[∇i, ∇j, ∇k, ∇l]` (formulación estándar de Discrete Shells /
/// Bridson). El reparto por los extremos de la arista usa la proyección de cada
/// ápice sobre la recta de la arista, lo que garantiza invariancia por
/// traslación (Σ∇ = 0) por construcción.
pub(crate) fn dihedral_gradient(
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
    state.masses.iter().zip(&state.velocities).map(|(m, v)| 0.5 * m * v.norm_squared()).sum()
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
    let sum: f64 = cp.faces.iter().filter_map(|f| face_angle_at(positions, &f.vertices, v)).sum();
    TAU - sum
}

/// Máximo defecto angular (en valor absoluto) sobre los vértices INTERIORES: el
/// certificado de desarrollabilidad del estado. ~0 en un estado isométrico;
/// crece si el papel se estira. Los vértices de borde se excluyen (su defecto
/// natural no es 2π).
pub fn max_interior_angular_defect(positions: &[Point3<f64>], cp: &CreasePattern) -> f64 {
    cp.interior_vertices().map(|v| angular_defect(positions, cp, v).abs()).fold(0.0, f64::max)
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
    /// Fracción de la velocidad que SOBREVIVE a cada subpaso. `1.0` = ninguna
    /// disipación (el integrador conservativo de 8.2, con sus certificados);
    /// `0.0` = totalmente sobreamortiguado, o sea CUASI-ESTÁTICO — la predicción
    /// `x + h·v` se vuelve `x` y el subpaso queda reducido a una barrida de
    /// proyección de constraints.
    ///
    /// Ese `0.0` no es un caso degenerado: es el régimen correcto para un mando.
    /// Ver [`FOLD_DAMPING`].
    pub damping: f64,
    /// Barridos de barras EXTRA al final de cada subpaso, después de las
    /// bisagras. `0` = el integrador certificado de 8.2.
    ///
    /// # Qué arregla
    ///
    /// El motor promete que «con `k_fold = 1` contra `k_stretch = 100` la
    /// isometría gana siempre», y con un solo barrido no ganaba: las bisagras se
    /// resuelven DESPUÉS de las barras, así que la última palabra sobre la
    /// longitud de una barra la tenía el pliegue. El papel se estiraba
    /// obedeciendo — y no paraba nunca. Dejando la simulación correr 2000 pasos
    /// con el objetivo FIJO, el estado se DEGRADABA en vez de asentarse:
    ///
    /// | patrón        | `0` → +2000 pasos   | `1` → +2000 pasos |
    /// |---------------|---------------------|-------------------|
    /// | non_rigid     | 8.5 % → **20.4 %**  | 8.9 % → 8.8 %     |
    /// | waterbomb 2×2 | 9.0 % → **24.8 %**  | 2.4 % → 4.0 %     |
    /// | waterbomb 3×3 | 15.2 % → **30.0 %** | 7.3 % → 10.1 %    |
    ///
    /// Eso no era un equilibrio, era una deriva: el número que se enseñaba
    /// dependía de dónde se parase el reloj.
    ///
    /// # Qué cuesta, y por eso el defecto es `0`
    ///
    /// Resolver el mismo constraint dos veces por subpaso **duplica su rigidez
    /// efectiva**. Está medido y no es sutil: el oscilador de una barra pasa de
    /// periodo 6.28 a 4.44, justo un factor √2. Eso rompe los tres certificados
    /// del integrador desnudo de 8.2 —frecuencia analítica y energía no
    /// creciente—, y esos certificados son los cimientos.
    ///
    /// Así que el integrador desnudo se queda como está y quien lo enciende es
    /// [`PhysicsSession`], por el mismo motivo por el que ya se aparta del
    /// certificado poniendo [`FOLD_DAMPING`]: ahí no se certifica conservación
    /// de nada, se enseña un papel a un usuario, y un papel que se estira
    /// solo mientras lo miras está mal.
    ///
    /// # Por qué UNO y no más
    ///
    /// Medido: con tres el `non_rigid` vuelve a derivar (19.1 %) y con diez el
    /// cierre se desploma al 48 %. Apretar la isometría por encima de esto ya no
    /// quita estirado, impide plegar.
    ///
    /// Y REORDENAR no sirve — probado: poner las bisagras primero y las barras
    /// después no añade proyección y conserva los certificados, pero tampoco
    /// arregla nada (el `non_rigid` deriva igual, a 31.5 %). Lo que quita la
    /// deriva es la proyección de más, no el orden.
    pub isometry_passes: usize,
}

impl Default for IntegratorParams {
    fn default() -> Self {
        Self {
            dt: 1.0 / 60.0,
            substeps: 20,
            // El integrador de 8.2 y sus certificados: sin barridos extra.
            isometry_passes: 0,
            // CONSERVATIVO por defecto: es el integrador de 8.2, y sus tres
            // certificados —momento lineal conservado, energía que no crece,
            // frecuencia analítica del oscilador— hablan de ESTE. Quien quiera
            // disipar lo pide (la sesión interactiva lo hace).
            damping: 1.0,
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
    xpbd_step_with_contacts(state, hinges, mat, params, pinned, fold_scale, &[], 0.0);
}

/// Como [`xpbd_step_scaled`], pero resolviendo además los CONTACTOS: cada par de
/// [`Contact`] se proyecta a una separación de al menos `thickness`.
///
/// # Por qué el contacto entra AQUÍ y no en la CCD
///
/// Porque la CCD solo sabe frenar, y frenar no separa. Mientras el constraint de
/// pliegue empuja las capas una contra otra en cada subpaso, un freno las deja
/// posadas donde estaban y el siguiente subpaso vuelve a empujar: la separación
/// resbala hacia cero paso a paso hasta que el papel se cruza. Medido en el
/// recorrido de `non_rigid`: las capas llegaban a 9e-14 sobre un papel de barra
/// 0.922 y acababan del otro lado.
///
/// Puesto como constraint del solver, el contacto compite en igualdad con el
/// pliegue y con las barras dentro del mismo Gauss-Seidel, que es donde se
/// decide el equilibrio. Es UNILATERAL —solo empuja al separar, nunca tira de
/// vuelta— porque dos capas alejadas no se atraen.
///
/// El orden dentro del subpaso no es indiferente: los contactos van los ÚLTIMOS,
/// después de barras y bisagras, para que la corrección que evita la penetración
/// sea la que quede escrita en las posiciones que la CCD va a auditar.
#[allow(clippy::too_many_arguments)]
pub fn xpbd_step_with_contacts(
    state: &mut PhysicsState,
    hinges: &[Hinge],
    mat: &Material,
    params: &IntegratorParams,
    pinned: &[bool],
    fold_scale: f64,
    contacts: &[Contact],
    thickness: f64,
) {
    let inv_mass: Vec<f64> = state
        .masses
        .iter()
        .enumerate()
        .map(
            |(i, &m)| {
                if pinned.get(i).copied().unwrap_or(false) || m == 0.0 {
                    0.0
                } else {
                    1.0 / m
                }
            },
        )
        .collect();
    let h = params.dt / params.substeps.max(1) as f64;
    let keep = params.damping.clamp(0.0, 1.0);
    for _ in 0..params.substeps.max(1) {
        xpbd_substep(
            state,
            hinges,
            mat,
            h,
            &inv_mass,
            fold_scale,
            keep,
            contacts,
            thickness,
            params.isometry_passes,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn xpbd_substep(
    state: &mut PhysicsState,
    hinges: &[Hinge],
    mat: &Material,
    h: f64,
    inv_mass: &[f64],
    fold_scale: f64,
    keep: f64,
    contacts: &[Contact],
    thickness: f64,
    isometry_passes: usize,
) {
    let x_prev = state.positions.clone();
    // Predicción explícita (sin fuerzas externas: x_pred = x + h·v).
    for (pos, (vel, &w)) in state.positions.iter_mut().zip(state.velocities.iter().zip(inv_mass)) {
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
            HingeKind::Fold => directed_fold_target(hg.rest_angle, fold_scale),
            HingeKind::Bending => hg.rest_angle,
        };
        solve_dihedral_to(&mut state.positions, inv_mass, hg, rest, 1.0 / hg.stiffness(mat), h);
    }
    // Los CONTACTOS los últimos: son la corrección que no puede quedar deshecha
    // por otra, porque es la única que la CCD audita después.
    for c in contacts {
        solve_contact(&mut state.positions, inv_mass, c, thickness);
    }
    // Actualización de velocidad implícita.
    for (vel, (pos, (prev, &w))) in
        state.velocities.iter_mut().zip(state.positions.iter().zip(x_prev.iter().zip(inv_mass)))
    {
        if w != 0.0 {
            *vel = (pos - prev) / h * keep;
        }
    }

    // ISOMETRÍA DE ÚLTIMO, y DESPUÉS de la velocidad — que es lo que la hace
    // gratis. Ver [`IntegratorParams::isometry_passes`].
    //
    // Puesta antes, esta corrección entra en `(x − x_prev)/h` y se convierte en
    // energía cinética: medido, el bucle de la sesión pasaba de 0.338 a 0.404 y
    // rompía su certificado de «no hay inyección». Puesta aquí es una
    // POST-ESTABILIZACIÓN pura: acerca las barras a su longitud de reposo sin
    // que nadie la lea como movimiento, así que solo puede BAJAR la energía
    // elástica y no puede subir la cinética.
    for _ in 0..isometry_passes {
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

/// Proyecta un contacto a la separación `thickness`: constraint de distancia
/// UNILATERAL entre las dos primitivas más cercanas del par.
///
/// `C = |d| − thickness`, activo solo cuando `C < 0`. El gradiente reparte la
/// corrección entre los cuatro nodos con los pesos del punto más cercano
/// (baricéntricos en la cara, paramétricos en la arista), y por construcción
/// `Σ∇C = 0`: la corrección CONSERVA el momento, igual que las de barra y
/// bisagra. Sin ese reparto el contacto empujaría el papel entero en una
/// dirección, que es un fallo mucho más visible que el que arregla.
///
/// Se resuelve DURO (sin compliance): dos capas de papel no se comprimen. La
/// compliance vive en las barras y las bisagras, que es donde hay una rigidez
/// física que graduar.
///
/// El caso `|d| ≈ 0` —las primitivas exactamente encima— se SALTA: no hay
/// dirección de separación que calcular, e inventarse una empujaría al azar. Es
/// un estado que la CCD tiene que haber impedido; si se llega ahí, callar es
/// mejor que mentir.
fn solve_contact(pos: &mut [Point3<f64>], w: &[f64], c: &Contact, thickness: f64) {
    let n = c.nodes;
    // Punto más cercano en cada primitiva y peso de cada nodo en él.
    let (p1, p2, grad_w) = match c.kind {
        ContactKind::VertexFace => {
            let bary =
                crate::ccd::closest_barycentric(&pos[n[0]], &pos[n[1]], &pos[n[2]], &pos[n[3]]);
            let q = Point3::from(
                pos[n[1]].coords * bary[0]
                    + pos[n[2]].coords * bary[1]
                    + pos[n[3]].coords * bary[2],
            );
            (pos[n[0]], q, [1.0, -bary[0], -bary[1], -bary[2]])
        }
        ContactKind::EdgeEdge => {
            let (s, t) =
                crate::ccd::closest_segment_params(&pos[n[0]], &pos[n[1]], &pos[n[2]], &pos[n[3]]);
            let a = pos[n[0]] + (pos[n[1]] - pos[n[0]]) * s;
            let b = pos[n[2]] + (pos[n[3]] - pos[n[2]]) * t;
            (a, b, [1.0 - s, s, -(1.0 - t), -t])
        }
    };
    let d = p1 - p2;
    let dist = d.norm();
    if dist <= CONTACT_DEGENERATE || dist >= thickness {
        return; // sin dirección fiable, o ya separadas: unilateral.
    }
    let dir = d / dist;
    let mut denom = 0.0;
    for k in 0..4 {
        denom += w[n[k]] * grad_w[k] * grad_w[k];
    }
    if denom == 0.0 {
        return; // los cuatro nodos fijos: nada que corregir.
    }
    let dlambda = (thickness - dist) / denom;
    for k in 0..4 {
        pos[n[k]] += dir * (w[n[k]] * grad_w[k] * dlambda);
    }
}

/// Separación por debajo de la cual el contacto no tiene dirección: las dos
/// primitivas están una encima de otra y cualquier normal es inventada.
const CONTACT_DEGENERATE: f64 = 1e-14;

/// Ángulo al que se EMPUJA un pliegue: su SENTIDO, no un valor alcanzable.
///
/// # El cambio de idea, y por qué
///
/// Antes esto era `rest_angle · progress`: «este pliegue debe medir tantos
/// grados». Suena razonable y es imposible de cumplir casi siempre, porque **los
/// ángulos diedros de un patrón NO son libres**. En un vértice de grado 4 eliges
/// uno y los otros tres quedan determinados por las ecuaciones de cierre
/// esférico; el espacio de formas plegadas tiene dimensión 1, y fijar cuatro
/// ángulos son cuatro condiciones sobre esa recta.
///
/// El coste era visible: en una cruz simétrica —patrón que cumple Kawasaki,
/// Maekawa y plano-plegabilidad— `planar` pide ±90° a los cuatro pliegues, y la
/// única forma que existe tiene dos a ±90° y **los otros dos a 0°**. Noventa
/// grados de diferencia entre lo pedido y lo posible. El papel no se retorcía
/// por un fallo del solver: se retorcía obedeciendo órdenes contradictorias.
///
/// Ahora se le pide el SENTIDO —montaña hacia fuera, valle hacia dentro— con
/// una intensidad que crece con `progress`, y **la geometría decide cuánto cede
/// cada pliegue**, porque el constraint es blando (`k_fold = 1` contra
/// `k_stretch = 100`: la isometría gana siempre).
///
/// # Por qué π y no π/2, que es lo MEDIDO
///
/// La diferencia con lo anterior es un factor 2 en la magnitud, y sin embargo el
/// comportamiento cambia de género. Con π/2 como objetivo BILATERAL, todo
/// pliegue que la geometría lleva más allá de 90° es TIRADO DE VUELTA, y el
/// papel pelea consigo mismo. Medido sobre el Miura 3×3: subiendo el indicador
/// de 0.8 a 1.0 el plegado total BAJABA de 4.57 a 3.59 radianes —el papel se
/// desplegaba al pedirle más— y al principio del recorrido dos de los cuatro
/// pliegues iban en el sentido CONTRARIO al de su asignación.
///
/// Con π casi ningún pliegue supera el objetivo, así que la bilateralidad deja
/// de tirar hacia atrás y actúa como un empuje dirigido — pero conserva el
/// control del indicador, que es lo que una restricción puramente unilateral
/// pierde (probado: con ella el papel se aplasta al 20 % del recorrido y el
/// resto del indicador no hace nada). Sobre las mismas medidas: 4 de 4 pliegues
/// en su sentido durante todo el recorrido, y el plegado total crece de 0.13 a
/// 12.48 radianes.
pub(crate) fn directed_fold_target(rest_angle: f64, progress: f64) -> f64 {
    // Reposo PLANO = sin sentido que empujar, y hay que decirlo explícitamente:
    // `(0.0_f64).signum()` es `+1`, no `0`. Sin esta guarda, toda bisagra de una
    // sesión construida con `from_pattern` —donde el reposo de los pliegues es 0
    // hasta que `folded_from_pattern` les pone su objetivo— recibiría la orden de
    // plegarse a +π, y un papel en reposo se retorcería solo.
    if rest_angle == 0.0 || !rest_angle.is_finite() {
        return 0.0;
    }
    // El signo lleva la asignación (montaña negativa, valle positiva, mismo
    // convenio que `planar`); la magnitud es el plegado TOTAL.
    rest_angle.signum() * MAX_FOLD_ANGLE * progress.clamp(0.0, 1.0)
}

/// Tope del empuje dirigido: hasta dónde se le pide doblar a un pliegue con el
/// mando al máximo. No es un objetivo que se espere alcanzar —cuánto cede cada
/// pliegue lo decide la geometría—, sino la intensidad máxima del empujón.
///
/// # π, que es el pliegue completo — y la historia de por qué estuvo capado
///
/// Durante un tiempo esto valió `0.7π`, y por una razón que era buena entonces:
/// con la simulación EN VIVO bajo el mando, pedir π aplastaba el papel contra sí
/// mismo, la CCD frenaba todo movimiento que fuera a autopenetrar y su parada
/// —inelástica— anulaba las velocidades. Aplastado, cada paso salía `Partial`,
/// las velocidades volvían a cero y el papel no acumulaba nunca el impulso para
/// separarse: al bajar el mando de 1.0 a 0.0 el plegado quedaba CONGELADO en
/// 10.74 rad, con la energía cinética en 0.00 exacto.
///
/// Esa razón MURIÓ con [`FoldTrajectory`]. Bajar el mando ya no simula nada: se
/// reproducen los fotogramas al revés, así que no hay nada que pueda quedarse
/// atrapado. La trampa solo podría darse en la pasada de ida, y no se da.
///
/// # Lo MEDIDO al quitar el tope
///
/// Cuánto llega a cerrarse el pliegue más cerrado con el mando al máximo:
///
/// | patrón           | 0.7π      | 0.85π | **π**     |
/// |------------------|-----------|-------|-----------|
/// | vértice suelto   | 85 % de π | 93 %  | **98 %**  |
/// | Miura 3×3        | 80 %      | 89 %  | **95 %**  |
/// | Miura del editor | 73 %      | 94 %  | **97 %**  |
///
/// Y lo que zanja el asunto: la geometría no empeora, MEJORA. En el vértice
/// suelto el estiramiento máximo de barra cae del 0.96 % al 0.03 % y el defecto
/// de desarrollabilidad de 0.0298 a 0.0024. Es coherente: dejar que el papel
/// llegue a su forma plegada real es un estado de MENOS energía que sujetarlo a
/// medio camino peleando contra el empuje.
///
/// # El otro limitador, medido y DESCARTADO
///
/// Con el tope en π, subir `k_fold` (la rigidez del pliegue) parece la siguiente
/// palanca. No lo es: gana un pelo en lo fácil —el vértice suelto pasa del 98 %
/// al 100 %— y ARRUINA lo difícil. Con `k_fold = 5` el Miura del editor CAE del
/// 97 % al 74 % y su estiramiento sube del 12.8 % al 20.4 %; con 20, al 37 %. Es
/// exactamente el equilibrio que este motor declara: con `k_fold = 1` contra
/// `k_stretch = 100` la isometría gana siempre, y el papel se dobla en vez de
/// estirarse. Se queda en 1.
///
/// # Lo que sigue sin arreglar
///
/// Que la CCD atrapa sigue siendo cierto para el camino SIN trayectoria (una
/// sesión montada a mano). La solución de raíz es que la detección continua
/// frene solo el movimiento que ACERCA las capas y deje pasar el que las SEPARA;
/// eso es trabajo en `ccd`, no aquí.
const MAX_FOLD_ANGLE: f64 = std::f64::consts::PI;

/// Proyecta un constraint diédrico hacia un ángulo de reposo DIRIGIDO `rest`
/// (distinto del propio de la bisagra: lo usa la continuación cuasi-estática).
///
/// Es BILATERAL a propósito, también para los pliegues: probé la variante
/// unilateral —que solo empuja en el sentido del pliegue y nunca tira de
/// vuelta— y aunque suena más fiel a «monta&ntilde;a hacia fuera, valle hacia
/// dentro», destruye el control del mando: el papel se aplasta con el indicador
/// al 20 % y el resto del recorrido no hace nada, porque nada frena el plegado.
/// El control del indicador exige que el equilibrio dependa de él, y eso lo da
/// la bilateralidad. Ver [`directed_fold_target`] para cómo se evita entonces
/// que tire de vuelta en la práctica.
/// Usa el mismo gradiente analítico que la energía; `Σ ∇C = 0` garantiza que la
/// corrección conserva el momento.
fn solve_dihedral_to(
    pos: &mut [Point3<f64>],
    w: &[f64],
    hg: &Hinge,
    rest: f64,
    alpha: f64,
    h: f64,
) {
    let idx = [hg.i, hg.j, hg.flap_a, hg.flap_b];
    // Las dos llamadas recalculan la arista, su norma y las dos normales, y NO
    // hace falta arreglarlo: factorizarlas en un marco compartido no cambió el
    // tiempo (825 µs contra 757 sobre una rejilla 9×9, o sea dentro del ruido),
    // porque el optimizador ya elimina el cálculo repetido — son dos funciones
    // pequeñas de la misma unidad con argumentos idénticos. Medido y descartado.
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
        Self { continuation_steps: 100, iterations_per_step: 40, compliance: 0.0 }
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
        // BILATERAL, y no es un descuido: este es el solver cuasi-estático
        // certificado (8.4), cuyo contrato es converger EXACTAMENTE a la
        // configuración de `bar_hinge_solve` en el límite rígido. Ahí el
        // `rest_angle` sí es un ángulo alcanzable —lo da el solver rígido— y la
        // bilateralidad es lo que hace que el equilibrio sea ESE y no otro.
        //
        // El empuje dirigido y unilateral de `directed_fold_target` es para la
        // simulación INTERACTIVA, donde el objetivo lo pone el mando del usuario
        // y no hay ninguna garantía de que sea alcanzable. Dos caminos con
        // contratos distintos: mezclarlos rompería el certificado.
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
fn relax_with_continuation(state: &mut PhysicsState, hinges: &[Hinge], params: &QuasiStaticParams) {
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
            // Las POSICIONES sí se escalan enteras, y no es negociable: el `toi`
            // se calculó para el trayecto lineal conjunto de todos los vértices,
            // así que mover a unos más que a otros recorre un camino DISTINTO
            // del que la CCD certificó y anula la garantía.
            for (pos, (o, p)) in state.positions.iter_mut().zip(old.iter().zip(proposed)) {
                *pos = o + (p - o) * t;
            }
            // Las VELOCIDADES no. Antes se anulaban TODAS, y ahí estaba el fallo
            // que el usuario describía: cuando la solapa de una esquina llegaba a
            // su tope, el papel entero perdía el impulso y los demás pliegues
            // dejaban de avanzar. Un contacto es local; su parada inelástica
            // también tiene que serlo.
            //
            // El conjunto se toma del estado YA frenado y con el umbral de la
            // propia CCD, así que son exactamente los nodos que participan en el
            // contacto que motivó el frenazo — ni uno más.
            for c in active_contacts(mesh, &state.positions, params.contact_gap) {
                for v in c.nodes {
                    state.velocities[v] = Vector3::zeros();
                }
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

/// Con qué se RELAJA cada muestra del recorrido de plegado.
///
/// Solo afecta a la construcción del recorrido por física: el camino rígido
/// (`bar_hinge`) sigue yendo primero y no pasa por aquí, y el paso en vivo
/// ([`PhysicsSession::step`] sin recorrido) sigue siendo XPBD.
///
/// # Por qué el valor por defecto sigue siendo XPBD
///
/// El gate para cambiarlo a `Newton` (criterio P5 de la spec `solver-newton-
/// cuasiestatico`: waterbomb 3×3 con fracción de plegado ≥ 0.85 y estirado
/// ≤ 3 %) NO se supera. MEDIDO (perfil `ci`, 120 muestras, waterbomb 3×3):
///
/// | solver | fracción | estirado |
/// |--------|----------|----------|
/// | XPBD   | 0.658    | 16.8 %   |
/// | Newton | 0.372    | 7.3 %    |
///
/// Newton estira menos que XPBD pero pliega bastante menos, y ningún `h` ni `γ`
/// del barrido (`barrido_newton`) lo lleva a los umbrales: converge en pocas
/// iteraciones a un mínimo local estacionario. El cuello de botella es el
/// PAISAJE DE ENERGÍA (pesos `k_fold`/`k_stretch` y objetivo uniforme
/// `directed_fold_target`), no el optimizador. Además, el criterio P6 (Miura
/// 4×4) falla en estirado (1.43 % frente a ≤ 1 %) y el coste en una malla de
/// 6×6 queda lejos del presupuesto (p95 26.7 ms frente a ≤ 6 ms).
///
/// Los umbrales de la spec no se han bajado: `Newton` queda como OPCIÓN
/// (`PhysicsSession::solver`) y el cambio de default se decidirá en el SDD del
/// modelo de energía (objetivos coherentes por pliegue y arranque desde un
/// recorrido factible), que es donde se ataca la causa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SolverKind {
    /// `relax_per_advance` pasos de XPBD por muestra. El comportamiento de
    /// siempre, y el valor por defecto.
    #[default]
    Xpbd,
    /// Una minimización de Newton implícito por muestra
    /// ([`crate::newton_fold::solve_sample`]).
    Newton,
}

/// Con qué se relaja CADA IMAGEN de la banda del afinado (la NEB de
/// [`PhysicsSession::begin_refinement`]).
///
/// Es el selector de la variante C del cambio `modelo-energia-plegado`: ¿puede
/// un Newton implícito con barrera de contacto hacer el trabajo del XPBD en el
/// paso que se lleva el 97 % del tiempo del afinado? `Xpbd` es el valor por
/// DEFECTO y es BIT A BIT el relajador de siempre (lo fijan la huella FNV del
/// XPBD de la sesión y `engine/tests/neb_huella_test.rs`).
///
/// # Por qué XPBD sigue siendo el defecto
///
/// Lo medido en el gate (2026-10-03, waterbomb 3×3, perfil `ci`,
/// `engine/tests/contact_barrier_experiment.rs`):
///
/// - CALIDAD: `Newton` la mejora. Cinco de las nueve celdas de la rejilla de la
///   barrera dejan el pico de estirado en 9.24–10.56 % frente al 11.53 % del
///   XPBD, con el mismo extremo (0.00 %), cero penetraciones y desenlace
///   `Adopted`.
/// - TIEMPO: el criterio E2 (≤ 0.5·T_x) NO se cumplía: 0.69–1.16·T_x en la NEB
///   3×3, y en 6×6 el Newton costaba 18–19 ms por imagen frente a 4.9–5.9 ms
///   del XPBD (3.5×; el criterio C.2 pide ≤ 2×).
/// - El perfil por bloques ([`BandProfile`], `engine/tests/neb_perfil.rs`)
///   corrigió la lectura del gate: el coste «común» de la NEB (CCD, ventanas de
///   reparación, resto) es ~3 % en el 3×3; casi todo el tiempo ES la
///   relajación, con XPBD y con Newton.
///
/// Mientras C.2 no se cumpla con los umbrales sin reinterpretar, el defecto
/// no cambia. Revertir es no tocar nada: no hay otro interruptor.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum BandRelaxer {
    /// `BAND_SWEEPS` barridos de XPBD con contactos (el de siempre).
    #[default]
    Xpbd,
    /// Una minimización de Newton implícito por imagen —solo bisagras de
    /// flexión, sin objetivo de pliegue— con la barrera de contacto dada.
    Newton(crate::newton_fold::BarrierParams),
}

/// Perfil por bloques del afinado de la banda (la NEB): dónde se va el tiempo.
///
/// Instrumentación de MEDIDA del cambio `modelo-energia-plegado` (variante C):
/// está apagada (`PhysicsSession::band_profile = None`, sin una sola llamada al
/// reloj) y, encendida, no cambia ningún resultado (lo fija
/// `engine/tests/neb_huella_test.rs`). Se lee con
/// `engine/tests/neb_perfil.rs`.
#[derive(Debug, Clone, Copy, Default)]
pub struct BandProfile {
    /// `refine_step` entero, sumado sobre todas las imágenes.
    pub pasos: std::time::Duration,
    /// Imágenes relajadas.
    pub imagenes: usize,
    /// `relax_band_image` entera (el relajador, sea XPBD o Newton).
    pub relajacion: std::time::Duration,
    /// Solo con XPBD: `active_contacts` previo a los barridos.
    pub xpbd_contactos: std::time::Duration,
    /// Solo con XPBD: los `BAND_SWEEPS` barridos.
    pub xpbd_barridos: std::time::Duration,
    /// `advance_with_ccd` que audita el desplazamiento de cada imagen.
    pub ccd: std::time::Duration,
    /// Ventanas de comprobación: `repair_band` sobre la candidata.
    pub ventana_reparacion: std::time::Duration,
    /// Ventanas de comprobación: Möller sobre toda la candidata y su estirado.
    pub ventana_chequeo: std::time::Duration,
    /// Estirado máximo de la banda al cerrar cada pasada.
    pub pasada_estirado: std::time::Duration,
    /// `finish_refinement` (reparación final, juicio y adopción).
    pub cierre: std::time::Duration,
    /// Desglose del Newton (a cero con XPBD).
    pub newton: crate::newton_fold::NewtonTimers,
}

/// Sesión de simulación física: todo el estado necesario para avanzar el papel.
#[derive(Debug, Clone)]
pub struct PhysicsSession {
    pub state: PhysicsState,
    pub hinges: Vec<Hinge>,
    pub mesh: CollisionMesh,
    pub material: Material,
    pub integrator: IntegratorParams,
    pub ccd: CcdParams,
    /// Grosor del papel: separación mínima a la que el solver mantiene dos
    /// capas. Va por encima de `ccd.contact_gap` a propósito — ver
    /// [`CCD_CONTACT_RATIO`].
    pub contact_thickness: f64,
    /// Fracción del `toi` que se recorre al frenar por contacto (`< 1`).
    pub safety: f64,
    /// Nodos fijos (masa infinita). Vacío = todo libre.
    pub pinned: Vec<bool>,
    /// Progreso del plegado en `[0, 1]`: los pliegues buscan `rest_angle ·
    /// fold_progress`. En 1 el papel está en su forma objetivo.
    pub fold_progress: f64,
    /// Cuánto avanza `fold_progress` por segundo, en VALOR ABSOLUTO. `0` =
    /// MANUAL: el progreso solo cambia si alguien lo fija (la rueda). El sentido
    /// lo lleva [`Self::fold_direction`].
    pub fold_rate: f64,
    /// Sentido del recorrido de la animación: `+1` plegando, `−1` desplegando.
    /// La animación va y VUELVE en bucle (ver [`Self::step`]), así que este
    /// signo se invierte solo en cada extremo.
    pub fold_direction: f64,
    /// Cuántos pasos de RELAJACIÓN se dan por cada avance del objetivo durante
    /// la animación. Ver [`RELAX_PER_ADVANCE`]: es lo que separa una animación
    /// limpia de una turbulencia.
    pub relax_per_advance: u32,
    /// Solver con el que se relaja cada muestra del recorrido. Ver [`SolverKind`].
    pub solver: SolverKind,
    /// Parámetros del solver de Newton (solo se leen con [`SolverKind::Newton`]).
    pub newton_params: crate::newton_fold::NewtonParams,
    /// Objetivo de cada pliegue en el Newton: el uniforme de siempre o un
    /// calendario por pliegue (ver [`crate::newton_fold::targets`]). Se lee SOLO
    /// en la rama Newton de [`Self::relax_sample`] (el XPBD no lo mira) y
    /// [`Self::begin_trajectory`] NO lo resetea: el calendario sale de OTRO
    /// recorrido (el rígido) y hay que poder fijarlo antes de recalcular.
    pub fold_targets: crate::newton_fold::targets::FoldTargets,
    /// Estado del Newton que sobrevive entre las muestras de UN recorrido
    /// (símbolo del Cholesky, ángulos desenvueltos). `None` hasta la primera
    /// muestra; [`Self::begin_trajectory`] lo reinicia.
    pub newton: Option<crate::newton_fold::NewtonWorkspace>,
    /// Lo que ha hecho el Newton en el recorrido en curso (ver
    /// [`crate::newton_fold::NewtonStats`]). A cero con `Xpbd`.
    pub newton_stats: crate::newton_fold::NewtonStats,
    /// Relajador de las imágenes de la banda del afinado. Ver [`BandRelaxer`].
    pub band_relaxer: BandRelaxer,
    /// Lo que ha hecho el Newton en las imágenes del último afinado (a cero con
    /// [`BandRelaxer::Xpbd`]). Se reinicia al empezar cada afinado.
    pub band_newton_stats: crate::newton_fold::NewtonStats,
    /// Perfil por bloques del afinado. `None` (lo normal) = sin relojes; con
    /// `Some(Default::default())` antes de [`Self::begin_refinement`] se acumula.
    /// Ver [`BandProfile`].
    pub band_profile: Option<BandProfile>,
    /// Pasos dados desde el último avance del objetivo. Interno del ritmo de la
    /// animación.
    pub steps_since_advance: u32,
    /// Pasos de relajación pendientes tras cambiar el plegado a mano. Sin esto,
    /// mover la rueda no haría nada: las velocidades son ~0 y la sesión se
    /// consideraría «quieta» antes de haber adoptado la forma nueva.
    pub pending_relax: u32,
    /// El RECORRIDO del plegado, precalculado. Cuando está, la forma del papel
    /// es una FUNCIÓN de [`Self::fold_progress`] y no se simula nada en vivo.
    /// Ver [`FoldTrajectory`] para por qué esto no es una optimización.
    pub trajectory: Option<FoldTrajectory>,
    /// Trabajo pendiente del recorrido, si aún se está calculando. `None` = ya
    /// está entero (o no hay recorrido). Ver [`PhysicsSession::begin_trajectory`].
    building: Option<TrajectoryBuild>,
    /// El refinado del recorrido EN SEGUNDO PLANO, si hay uno en marcha. Ver
    /// [`BandRefine`].
    refining: Option<BandRefine>,
    /// Cómo terminó el último afinado. Ver [`RefinementOutcome`].
    last_refinement: Option<RefinementOutcome>,
}

/// Cómo terminó un afinado de recorrido, para que se pueda CONTAR.
///
/// Existe porque el afinado corre en segundo plano y puede tirar su propio
/// trabajo, y hacerlo callando es lo peor de las dos cosas: el usuario espera,
/// paga el cómputo, y no distingue «no hacía falta afinar» de «se calculó una
/// mejora real y no se adoptó».
///
/// El caso que lo motivó: el waterbomb 5×5 bajaba de 12.95 % a 11.44 % con todas
/// las ventanas limpias y se descartaba entero por no batir un margen del 20 %,
/// después de 13.6 s de segundo plano. Esa puerta ya no existe —ver
/// [`band_is_worth_adopting`]— pero el desenlace sí sigue haciendo falta: una
/// banda puede quedar peor tras reparar sus imágenes sucias, y entonces no
/// entra, y hay que poder decirlo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RefinementOutcome {
    /// La banda ENTRÓ: el pico del recorrido pasó de `antes` a `despues`.
    Adopted {
        /// Pico de estirado del recorrido que había, como fracción.
        antes: f64,
        /// Pico del recorrido que se adopta, como fracción.
        despues: f64,
    },
    /// Se calculó una banda pero no se adoptó: reparar sus imágenes sucias
    /// deshizo la ganancia y quedaba peor que el recorrido que había. `mejor` es
    /// lo que llegó a valer. Ver [`band_is_worth_adopting`].
    NotWorthIt {
        /// Pico del recorrido que se conserva, como fracción.
        antes: f64,
        /// Pico al que llegó la banda descartada, como fracción.
        mejor: f64,
    },
    /// Ninguna candidata quedó limpia: no había nada que adoptar.
    NoCleanBand {
        /// Pico del recorrido que se conserva, como fracción.
        antes: f64,
    },
}

/// Refinado del recorrido por el MÉTODO DE LA CUERDA, sobre una tabla aparte.
///
/// # Cómo se mueven las imágenes, y por qué NO se reparametriza
///
/// Cada imagen se relaja sobre la variedad rígida —barras duras, paneles planos,
/// SIN objetivo de pliegue: los ángulos de crease quedan libres— y a ese
/// desplazamiento se le QUITA la componente tangencial a la banda. Eso, y solo
/// eso, es lo que mantiene las 121 imágenes repartidas: sin la proyección
/// resbalan hacia el mínimo más cercano —el plano o el plegado— y se amontonan
/// en los dos extremos con el medio vacío.
///
/// El paso lo AUDITA LA CCD, y ahí está el truco: un desplazamiento es un
/// MOVIMIENTO, y un movimiento la CCD sabe frenarlo.
///
/// ## Lo que se probó antes y no valía
///
/// **El método de la cuerda** (E, Ren y Vanden-Eijnden), que reparte las
/// imágenes por longitud de arco en vez de proyectar. Converge igual de bien
/// —bajaba el pico del waterbomb 2×2 del 11.55 % al 2.40 %— y es INSERVIBLE:
/// **75 de sus 121 imágenes se atravesaban**. La causa es estructural, no un
/// ajuste: repartir por arco INTERPOLA EN LÍNEA RECTA entre imágenes, y con las
/// capas apiladas esa recta pasa por dentro del papel. No es un movimiento, así
/// que no hay nada que la CCD pueda frenar. Y rechazar las imágenes
/// reparametrizadas que penetren tampoco vale: la banda pierde el espaciado y el
/// estirado se dispara al 47 %.
///
/// **El muelle del NEB clásico**, que es lo que en teoría sustituye a la
/// reparametrización. Medido, ESTORBA: con `k = 0` el waterbomb 2×2 termina en
/// 2.38 % y con `k = 0.1` en 13.84 % — y encima reaparece una penetración. La
/// proyección perpendicular ya hace el trabajo ella sola.
///
/// **Reparametrizar en espacio de ÁNGULOS** (interpolar los diedros y
/// reconstruir posiciones). Refutado en el primer intento: la reconstrucción
/// coloca las caras por BFS, y unos ángulos interpolados no cierran los lazos,
/// así que DESGARRA el papel. Estirado del 247 % en el 2×2 y del 376 % en el
/// 3×3, con 112 y 119 imágenes atravesándose.
///
/// # Lo que gana, medido
///
/// | patrón        | antes (pico / extremo) | después                 | coste  |
/// |---------------|------------------------|-------------------------|--------|
/// | waterbomb 1×1 | 7.28 % / 0.61 %        | *no arranca: ya es bueno* | 0 ms |
/// | waterbomb 2×2 | 10.68 % / 3.80 %       | **2.07 % / 0.00 %**     | 9.5 s  |
/// | waterbomb 3×3 | 12.67 % / 12.67 %      | **7.87 % / 0.00 %**     | 4.8 s  |
/// | waterbomb 4×4 | 14.13 % / 14.13 %      | **2.69 % / 0.00 %**     | 30 s   |
///
/// El extremo sale isométrico EXACTO porque el extremo ES el anclaje, y con él
/// el papel CIERRA: todos los pliegues por encima de `0.99·π` con el mando al
/// máximo, cuando antes el 3×3 se quedaba en un 66 % de cierre medio.
///
/// # El waterbomb 3×3, que es el que peor sale, y lo que se sabe de él
///
/// Se queda en 7.87 % mientras el 2×2 y el **4×4 —que es más grande—** bajan de
/// 3 %. No es cuestión de tamaño ni de presupuesto: dejándolo correr las 300
/// pasadas su banda se DEGRADA hasta que la puerta la rechaza entera. Mejora
/// hasta la pasada 80 y a partir de ahí empeora. Por qué justo este patrón, no
/// se sabe todavía; lo que sí está resuelto es que ya no hace daño, porque se
/// adopta la mejor candidata vista y no la última.
///
#[derive(Debug, Clone)]
struct BandRefine {
    /// Las imágenes. La primera (plano) y la última (plegado isométrico) son
    /// los ANCLAJES y no se tocan nunca.
    band: Vec<Vec<Point3<f64>>>,
    /// Solo las bisagras de FLEXIÓN. Durante el refinado los ángulos de pliegue
    /// quedan LIBRES: lo que se busca es el camino de mínima deformación entre
    /// los dos anclajes, y un objetivo de pliegue lo sesgaría hacia el mismo
    /// sitio del que se viene.
    bending: Vec<Hinge>,
    /// Pasadas completas terminadas sobre la banda.
    pass: u32,
    /// Siguiente imagen por relajar en la pasada en curso.
    next: usize,
    /// Estirado máximo del recorrido que hay HOY: lo que la banda tiene que
    /// batir para ganarse el sitio.
    baseline: f64,
    /// El mejor estirado que la banda ha llegado a tener. Sirve para detectar
    /// que dejó de mejorar y parar.
    mejor: f64,
    /// La mejor banda vista, que es la que se juzga al final.
    la_mejor: Vec<Vec<Point3<f64>>>,
    /// El mejor estirado al abrir la ventana de comprobación en curso.
    al_abrir_ventana: f64,
    /// Ventanas seguidas sin ganar lo suficiente.
    stalled: u32,
    /// La banda de PARTIDA, que se sabe limpia. Es a donde se retrocede al
    /// reparar una imagen que acabó atravesándose.
    original: Vec<Vec<Point3<f64>>>,
    /// Estado del Newton de la banda ([`BandRelaxer::Newton`]): VIVE TODO EL
    /// AFINADO, porque el patrón disperso crece con los contactos y recrearlo por
    /// imagen pagaría el análisis simbólico cada vez. Vacío con `Xpbd`.
    newton_ws: crate::newton_fold::NewtonWorkspace,
}

/// El cálculo del recorrido A MEDIAS: por dónde va y con qué papel.
#[derive(Debug, Clone)]
struct TrajectoryBuild {
    /// Muestras que tendrá el recorrido terminado.
    samples: usize,
    /// La siguiente por calcular (de `1` a `samples`).
    next: usize,
    /// El papel del CONSTRUCTOR, que va por delante del que se muestra.
    work: PhysicsState,
}

/// El RECORRIDO del plegado: la forma del papel en cada punto del camino de
/// plano a plegado, calculada de una vez y de una sola pasada.
///
/// # Por qué esto existe, que es lo importante
///
/// Un mando de plegado promete una cosa muy concreta: **a cada posición del
/// mando le corresponde UNA forma**. Súbelo y el papel se cierra; bájalo y
/// deshace exactamente lo que hizo. Eso es una relación CINEMÁTICA: la forma es
/// función de la posición, y de nada más.
///
/// Lo que había debajo era una simulación DINÁMICA persiguiendo un objetivo: con
/// masa, con inercia y con un paisaje de energía lleno de mínimos locales. En un
/// sistema así la forma no depende de dónde está el mando sino de TODO EL
/// HISTORIAL de cómo llegaste hasta ahí. Son dos animales distintos, y el
/// segundo no puede cumplir la promesa del primero por mucho que se le afine.
///
/// # Lo MEDIDO
///
/// Recorriendo el mando de 0 a 1 y de vuelta a 0, sobre tres patrones (un
/// vértice, Miura 3×3, y uno no rígido), contando cuántas veces el plegado total
/// va en contra del mando:
///
/// | patrón     | subiendo | bajando | plegado al volver a 0 |
/// |------------|----------|---------|-----------------------|
/// | 1 vértice  | 0        | **7**   | **1.71 rad** (¡no es plano!) |
/// | Miura 3×3  | 0        | 0       | 0.16 rad              |
/// | no rígido  | 12       | 6       | 1.43 rad              |
///
/// La IDA sale limpia; la VUELTA no, porque ya no parte del mismo sitio. Y con
/// siete tramos en los que bajar el mando PLIEGA MÁS, lo que el usuario ve es un
/// papel que hace lo que le da la gana.
///
/// Barrí además la amortiguación (1.0, 0.99, 0.95, 0.9, 0.7, 0.5, 0.2, 0.0) por
/// si la culpa era de la inercia: **no lo es, y amortiguar de más empeora** —con
/// 0.0, o sea cuasi-estático puro, el patrón no rígido retrocede en los 20
/// tramos de la ida, porque sin inercia el papel se queda atrapado en el primer
/// mínimo local que encuentra. La inercia es lo que le hace saltar la barrera.
///
/// # Cómo se resuelve
///
/// Se hace la pasada limpia UNA VEZ —la de ida, la monótona, con la inercia
/// puesta— y se GUARDA. A partir de ahí el mando no simula: **lee**. La vuelta
/// recorre exactamente los mismos fotogramas al revés porque son los mismos
/// fotogramas, y la animación en bucle es ese recorrido ida y vuelta. Sin
/// deriva, sin temblor y sin historia: la forma plegada es una propiedad del
/// PATRÓN, no de con qué prisa moviste el ratón.
#[derive(Debug, Clone)]
pub struct FoldTrajectory {
    /// `frames[k]` es la forma en `progress = k / samples`. Puede estar
    /// INCOMPLETO mientras se calcula; nunca vacío (el fotograma plano se
    /// calcula antes de nada).
    frames: Vec<Vec<Point3<f64>>>,
    /// Cuántos fotogramas tendrá terminado. Es esto —y no `frames.len()`— lo
    /// que fija la escala del mando: si el recorrido a medias reescalara el
    /// mando, el papel iría dando tirones hacia atrás según se va calculando.
    samples: usize,
}

impl FoldTrajectory {
    /// Los fotogramas calculados hasta ahora (solo lectura): `frame_data()[k]` es la
    /// forma en `progress = k / samples`. Los usa el calendario de objetivos
    /// del Newton, que mide el diedro de cada bisagra sobre cada fotograma.
    pub fn frame_data(&self) -> &[Vec<Point3<f64>>] {
        &self.frames
    }

    /// Escribe en `out` la forma correspondiente a `progress ∈ [0, 1]`,
    /// interpolando entre los dos fotogramas que lo rodean.
    ///
    /// Con el recorrido a medias, pedir más allá de lo calculado devuelve el
    /// último fotograma que hay: el mando llega hasta donde llega el cálculo y
    /// va alcanzando el final según avanza, en vez de mentir.
    ///
    /// La interpolación lineal entre dos formas isométricas ACORTA un pelo las
    /// barras (la cuerda es más corta que el arco), y por eso el muestreo es
    /// denso: ver [`TRAJECTORY_SAMPLES`] para el error medido.
    pub fn write_into(&self, progress: f64, out: &mut [Point3<f64>]) {
        let last = self.frames.len() - 1;
        let x = progress.clamp(0.0, 1.0) * self.samples as f64;
        let lo = (x.floor() as usize).min(last);
        let hi = (lo + 1).min(last);
        let t = if hi > lo { x - lo as f64 } else { 0.0 };
        let (a, b) = (&self.frames[lo], &self.frames[hi]);
        for i in 0..out.len().min(a.len()) {
            out[i] = a[i] + (b[i] - a[i]) * t;
        }
    }

    /// Cuántos fotogramas hay CALCULADOS.
    pub fn frames(&self) -> usize {
        self.frames.len()
    }

    /// Fracción del recorrido ya calculada, en `[0, 1]`.
    pub fn completeness(&self) -> f64 {
        (self.frames.len() - 1) as f64 / self.samples as f64
    }
}

/// Lo que quien llama YA sabe del plegado rígido de un patrón, para que
/// [`PhysicsSession::folded_from_pattern_with`] no lo vuelva a preguntar.
///
/// Preguntarlo es `bar_hinge_solve`, y es CARO: medido con un patrón de la
/// comunidad de 886 creases, 105 s en release para concluir que el papel es
/// rígido. El paso a 3D lo preguntaba dos veces seguidas —al validar y otra vez
/// aquí dentro— sobre el mismo patrón.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RigidHint {
    /// No se sabe: se pregunta.
    Unknown,
    /// `bar_hinge_solve` con la configuración POR DEFECTO ya devolvió `Err`
    /// sobre este mismo patrón (típicamente, al validarlo).
    SolveFailed,
}

impl PhysicsSession {
    /// Construye la sesión en reposo (plano) desde un CP.
    pub fn from_pattern(
        cp: &CreasePattern,
        params: &PhysicsParams,
        material: Material,
    ) -> Result<Self, PhysicsError> {
        let state = PhysicsState::rest_from_pattern(cp, params)?;
        // El material entra dicho a la escala CANÓNICA y se traduce al tamaño
        // real de ESTE papel. Sin esto el mismo dibujo pliega distinto según lo
        // grande que se haya dibujado: ver [`Material::for_paper_of_size`].
        let escala = characteristic_length(&state);
        let material = material.for_paper_of_size(escala);
        Ok(PhysicsSession {
            state,
            hinges: hinges_from_pattern(cp)?,
            mesh: collision_mesh(cp),
            material,
            integrator: IntegratorParams {
                // La sesión DISIPA, al revés que el integrador desnudo de 8.2:
                // aquí no se certifica conservación de nada, se muestra un papel
                // a un usuario, y un papel que no para de temblar está mal. Ver
                // [`FOLD_DAMPING`] para el valor y por qué no es más bajo.
                damping: FOLD_DAMPING,
                // La isometría con la última palabra: ver
                // [`IntegratorParams::isometry_passes`]. Aquí sí, por el mismo
                // motivo que la amortiguación de arriba.
                isometry_passes: 1,
                ..IntegratorParams::default()
            },
            // El grosor y el umbral de la CCD son LONGITUDES, así que se
            // traducen al tamaño de este papel igual que el material.
            ccd: CcdParams { contact_gap: ccd_contact_gap_for(escala), ..CcdParams::default() },
            contact_thickness: contact_thickness_for(escala),
            safety: 0.9,
            pinned: Vec::new(),
            fold_progress: 1.0,
            fold_rate: 0.0,
            fold_direction: 1.0,
            relax_per_advance: RELAX_PER_ADVANCE,
            solver: SolverKind::default(),
            newton_params: crate::newton_fold::NewtonParams::default(),
            fold_targets: crate::newton_fold::targets::FoldTargets::default(),
            newton: None,
            newton_stats: crate::newton_fold::NewtonStats::default(),
            band_relaxer: BandRelaxer::default(),
            band_newton_stats: crate::newton_fold::NewtonStats::default(),
            band_profile: None,
            steps_since_advance: 0,
            pending_relax: 0,
            trajectory: None,
            building: None,
            refining: None,
            last_refinement: None,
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
        Self::folded_from_pattern_with(cp, params, material, RigidHint::Unknown)
    }

    /// [`Self::folded_from_pattern`] con lo que quien llama ya sabe del plegado
    /// rígido. Ver [`RigidHint`].
    ///
    /// La pista solo se usa si es APLICABLE: `SolveFailed` habla del solver
    /// sobre los objetivos DEL PATRÓN, y aquí se pregunta sobre ±0,99·π (ver
    /// [`rigid_targets`]). Si no coinciden, la respuesta podría no ser la misma
    /// y se vuelve a preguntar en vez de fiarse. Con los patrones del editor
    /// coinciden siempre: `planar` pone esos mismos objetivos.
    pub fn folded_from_pattern_with(
        cp: &CreasePattern,
        params: &PhysicsParams,
        material: Material,
        hint: RigidHint,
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
        // Primero se PREGUNTA si este patrón tiene trayectoria rígida. Si la
        // tiene, esa es la buena y no hay nada que simular: ver
        // [`rigid_trajectory`]. Si no, se construye por física a trozos —
        // ver [`Self::begin_trajectory`] para por qué no de una vez.
        let ya_se_sabe = hint == RigidHint::SolveFailed && rigid_targets_match(cp);
        let rigida = if ya_se_sabe { None } else { rigid_trajectory(cp) };
        match rigida {
            Some(t) => {
                session.trajectory = Some(t);
                session.building = None;
                session.pending_relax = 0;
                session.sample_trajectory();
            }
            None => session.begin_trajectory(TRAJECTORY_SAMPLES),
        }
        Ok(session)
    }

    /// Arranca el cálculo del recorrido de plegado, SIN terminarlo.
    ///
    /// Deja listo el fotograma del papel plano y encarga el resto a
    /// [`Self::step`], que va calculando una muestra por paso. Mientras tanto la
    /// sesión ya es usable: el mando gobierna el trozo que haya calculado.
    ///
    /// # Por qué a trozos y no de una vez
    ///
    /// Porque calcularlo entero CONGELA. El coste está medido, en release
    /// nativo: 93 ms un waterbomb 2×2, 508 ms un 4×4, 1127 ms un 6×6 (85
    /// vértices, 144 caras). En wasm hay que multiplicar. Un segundo largo de
    /// interfaz muerta al pasar a 3D es un fallo nuevo, no un arreglo.
    ///
    /// Y no se puede abaratar bajando la calidad: barriendo muestras y pasos
    /// sobre el waterbomb 5×5 (100 caras), contando pliegues que doblan al
    /// revés,
    ///
    /// | muestras × pasos | coste  | pliegues al revés |
    /// |------------------|--------|-------------------|
    /// | **120 × 8**      | 754 ms | **0**             |
    /// | 120 × 4          | 355 ms | 417               |
    /// | 60 × 8           | 352 ms | 147               |
    /// | 60 × 2           | 91 ms  | 426               |
    ///
    /// Solo el ajuste completo respeta la asignación del patrón; todos los
    /// atajos pliegan cientos de creases en el sentido contrario al dibujado —
    /// y encima marcan MÁS plegado total, que es el papel haciendo violencia,
    /// no plegándose. Así que el coste es el que es y lo que toca es repartirlo.
    ///
    /// El grueso del tiempo, dicho sea de paso, no es la física: es que
    /// `ccd::broad_phase_candidates` reconstruye dos BVH en cada llamada.
    /// Arreglarlo ahí beneficiaría también al camino en vivo, y es trabajo de
    /// `ccd`, no de aquí.
    pub fn begin_trajectory(&mut self, samples: usize) {
        let samples = samples.max(1);
        // Se calcula SIMULANDO, así que la trayectoria vieja no debe estorbar.
        self.trajectory = None;
        self.building = None;
        let (progress, rate) = (self.fold_progress, self.fold_rate);
        self.fold_rate = 0.0;
        // El fotograma 0 se RELAJA como todos los demás. Empujar aquí el estado
        // sembrado en bruto sería meter un fotograma de otra naturaleza al
        // principio del recorrido: la siembra saca los flaps del plano a lo
        // bruto —lo justo para romper la bifurcación— y en patrones con caras
        // que se solapan eso se lee como bisagras a ±π. Medido sobre
        // `non_rigid`: dos bisagras marcaban −3.005 y +3.048 con el papel PLANO,
        // y saltaban a ~0 en el fotograma siguiente. Un salto así al principio
        // del mando es justo lo que el recorrido precalculado viene a eliminar.
        self.fold_progress = 0.0;
        // Recorrido nuevo, workspace nuevo: el patrón de Newton es el de ESTA malla.
        self.newton = None;
        self.newton_stats = Default::default();
        self.relax_sample(0.0);
        let mut frames = Vec::with_capacity(samples + 1);
        frames.push(self.state.positions.clone());
        self.building = Some(TrajectoryBuild { samples, next: 1, work: self.state.clone() });
        self.trajectory = Some(FoldTrajectory { frames, samples });
        self.fold_rate = rate;
        self.fold_progress = progress;
        self.pending_relax = 0;
        self.sample_trajectory();
    }

    /// Fija el objetivo de los pliegues del Newton. Un calendario de OTRO número
    /// de bisagras que el de la sesión se rechaza sin cambiar nada.
    pub fn set_fold_targets(
        &mut self,
        targets: crate::newton_fold::targets::FoldTargets,
    ) -> Result<(), crate::newton_fold::targets::ScheduleError> {
        use crate::newton_fold::targets::{FoldTargets, ScheduleError};
        if let FoldTargets::Schedule(s) = &targets {
            if s.n_hinges() != self.hinges.len() {
                return Err(ScheduleError::HingeCount {
                    expected: self.hinges.len(),
                    got: s.n_hinges(),
                });
            }
        }
        self.fold_targets = targets;
        Ok(())
    }

    /// Calendario de objetivos que sale del recorrido que la sesión TIENE ahora
    /// (típicamente el rígido, recién construido por `folded_from_pattern`):
    /// mide el diedro de cada bisagra de la sesión sobre cada fotograma. `None`
    /// si no hay recorrido; `Some(Err)` si no valida (ver
    /// [`crate::newton_fold::targets::TargetSchedule::from_frames`]).
    pub fn fold_targets_from_trajectory(
        &self,
    ) -> Option<
        Result<
            crate::newton_fold::targets::TargetSchedule,
            crate::newton_fold::targets::ScheduleError,
        >,
    > {
        let t = self.trajectory.as_ref()?;
        Some(crate::newton_fold::targets::TargetSchedule::from_frames(t.frame_data(), &self.hinges))
    }

    /// Adopta como objetivo el calendario de [`Self::fold_targets_from_trajectory`].
    /// Si no hay recorrido o no valida, la sesión DEGRADA a objetivo uniforme (no
    /// se queda con uno viejo, que sería de otro recorrido) y devuelve el motivo.
    pub fn adopt_fold_targets_from_trajectory(
        &mut self,
    ) -> Result<(), crate::newton_fold::targets::ScheduleError> {
        use crate::newton_fold::targets::{FoldTargets, ScheduleError};
        let calendario = self
            .fold_targets_from_trajectory()
            .unwrap_or(Err(ScheduleError::TooFewFrames { got: 0 }));
        match calendario {
            Ok(s) => self.set_fold_targets(FoldTargets::Schedule(s)),
            Err(e) => {
                self.fold_targets = FoldTargets::Uniform;
                Err(e)
            }
        }
    }

    /// Calcula el recorrido ENTERO ahora mismo, bloqueando.
    ///
    /// Es [`Self::begin_trajectory`] llevado hasta el final de un tirón: lo que
    /// quiere un test o un uso sin bucle de frames donde no hay nada que
    /// congelar. El visor NO usa esto — reparte el trabajo con [`Self::step`].
    pub fn precompute_trajectory(&mut self, samples: usize) {
        self.begin_trajectory(samples);
        while self.building.is_some() {
            self.build_next_sample();
        }
    }

    /// ¿El recorrido está calculado del todo?
    pub fn trajectory_is_ready(&self) -> bool {
        self.building.is_none() && self.trajectory.is_some()
    }

    /// Relaja el estado actual hacia el plegado `progress`: UNA muestra del
    /// recorrido, con el solver elegido en [`Self::solver`].
    ///
    /// Es el único sitio donde se construyen muestras (el fotograma 0 de
    /// [`Self::begin_trajectory`] y [`Self::build_next_sample`]), así que cambiar
    /// de solver es cambiar un campo. Con `Xpbd` es exactamente el bucle de
    /// siempre.
    fn relax_sample(&mut self, progress: f64) {
        match self.solver {
            SolverKind::Xpbd => {
                for _ in 0..self.relax_per_advance.max(1) {
                    self.integrate_once(progress);
                }
            }
            SolverKind::Newton => {
                let mut ws = self.newton.take().unwrap_or_default();
                let informe = crate::newton_fold::solve_sample(
                    &mut self.state,
                    &self.hinges,
                    &self.material,
                    &self.mesh,
                    &self.ccd,
                    self.safety,
                    &self.pinned,
                    progress,
                    &self.newton_params,
                    &self.fold_targets,
                    &mut ws,
                );
                self.newton_stats.record(&informe);
                self.newton = Some(ws);
            }
        }
    }

    /// ¿Se está calculando el recorrido AHORA? Es lo que el visor enseña como
    /// «plegando…». No es `!trajectory_is_ready()`: una sesión sin recorrido
    /// tampoco está lista, y no por eso está calculando nada.
    pub fn is_building_trajectory(&self) -> bool {
        self.building.is_some()
    }

    /// Calcula UNA muestra más del recorrido. Sin nada pendiente, no hace nada.
    ///
    /// El papel que se muestra no es el que el constructor está moviendo: el
    /// estado de trabajo va por dentro ([`TrajectoryBuild::work`]) y se
    /// intercambia. Sin eso, mientras se calcula el recorrido el usuario vería
    /// el papel salir corriendo por su cuenta hacia el final del plegado — que
    /// es, literalmente, el fallo que todo esto viene a arreglar.
    fn build_next_sample(&mut self) {
        let Some(mut b) = self.building.take() else {
            return;
        };
        let (k, n) = (b.next, b.samples);
        b.next += 1;
        std::mem::swap(&mut self.state, &mut b.work);
        self.relax_sample(k as f64 / n as f64);
        if let Some(t) = self.trajectory.as_mut() {
            t.frames.push(self.state.positions.clone());
        }
        std::mem::swap(&mut self.state, &mut b.work);
        if b.next <= n {
            self.building = Some(b);
        }
        self.sample_trajectory();
    }

    /// Avanza un frame del RECORRIDO del plegado.
    ///
    /// Con la trayectoria precalculada —que es el caso normal— aquí no se
    /// simula nada: se avanza el progreso y se LEE la forma que le corresponde.
    /// La simulación ya ocurrió, una vez, al construir la sesión.
    ///
    /// La animación va Y VUELVE, en bucle: al llegar a un extremo se invierte el
    /// sentido en vez de pararse. Plegar es un MOVIMIENTO, y para leerlo hace
    /// falta verlo entero y repetido —igual que un plegador enseña el paso
    /// abriendo y cerrando—; pararse en «plegado» deja al espectador con una
    /// foto y obliga a rebobinar a mano para volver a verlo.
    pub fn step(&mut self) -> StepOutcome {
        // Lo primero, terminar de calcular el recorrido si falta: una muestra
        // por paso. El visor da varios pasos por frame, así que el recorrido se
        // completa en un puñado de frames y el mando funciona desde el primero,
        // sobre el trozo que haya. Ver [`Self::begin_trajectory`].
        if self.building.is_some() {
            self.build_next_sample();
            return StepOutcome::Full;
        }
        if self.fold_rate > 0.0 {
            self.advance_animation();
        }
        if self.trajectory.is_some() {
            // La forma es FUNCIÓN del progreso: no hay nada que relajar. Pero
            // sí puede haber un recorrido MEJOR cociéndose aparte, y este es su
            // trocito de tiempo. Ver [`BandRefine`].
            self.pending_relax = 0;
            if self.refining.is_some() {
                self.refine_step();
            }
            self.sample_trajectory();
            return StepOutcome::Full;
        }
        // Camino sin trayectoria (sesiones construidas a mano, y los tests del
        // integrador): se simula persiguiendo el objetivo. El objetivo avanza
        // UNA VEZ cada `relax_per_advance` pasos y los demás RELAJAN hacia él;
        // esa separación es la diferencia entre una animación limpia y una
        // turbulencia, y está MEDIDA: moviendo el objetivo en cada paso el papel
        // acumula energía cinética que nunca se disipa (se queda en el pico,
        // ~1.2 en el Miura 3×3), porque el solver persigue una forma que se le
        // escapa antes de alcanzarla. Con cuatro pasos de relajación por avance
        // el pico baja 14 veces y la energía final 114; con dieciséis, 73.
        if self.fold_rate > 0.0 {
            self.pending_relax = RELAX_STEPS_AFTER_CHANGE;
        }
        self.pending_relax = self.pending_relax.saturating_sub(1);
        let scale = self.fold_progress;
        self.integrate_once(scale)
    }

    /// Mueve `fold_progress` un frame en el sentido actual, rebotando en los
    /// extremos.
    ///
    /// El avance se raciona: uno cada `relax_per_advance` pasos. Sin trayectoria
    /// es para dar tiempo al solver; CON trayectoria no hace falta, pero el
    /// racionamiento se mantiene porque es lo que fija el RITMO — el visor da
    /// ocho pasos por frame, así que con ocho pasos por avance el progreso corre
    /// exactamente a `fold_rate` por segundo, que es lo prometido. Quitarlo
    /// multiplicaría por ocho la velocidad de la animación.
    fn advance_animation(&mut self) {
        self.steps_since_advance += 1;
        if self.steps_since_advance < self.relax_per_advance.max(1) {
            return;
        }
        self.steps_since_advance = 0;
        let next = self.fold_progress + self.fold_rate * self.fold_direction * self.integrator.dt;
        if next >= 1.0 {
            self.fold_progress = 1.0;
            self.fold_direction = -1.0;
        } else if next <= 0.0 {
            self.fold_progress = 0.0;
            self.fold_direction = 1.0;
        } else {
            self.fold_progress = next;
        }
    }

    // -----------------------------------------------------------------
    // Refinado del recorrido en SEGUNDO PLANO (método de la cuerda)
    // -----------------------------------------------------------------

    /// Arranca el refinado del recorrido. `true` si había algo que refinar y se
    /// pudo empezar.
    ///
    /// Se niega —devolviendo `false`, sin tocar nada— en los tres casos en los
    /// que no tiene sentido gastar el presupuesto:
    ///
    /// 1. **No hay recorrido todavía**, o ya se está refinando.
    /// 2. **No hay nada que ganar**: el recorrido actual ya es isométrico dentro
    ///    de [`DISTORTION_WARNING`].
    /// 3. **No hay ANCLAJE.** La banda necesita fijar el extremo plegado, y ese
    ///    extremo tiene que existir: se construye poniendo todas las creases a
    ///    ±π con el signo del dibujo y reconstruyendo posiciones. Para los
    ///    waterbomb sale isométrico exacto (0.000 % de estirado, medido), pero
    ///    para un patrón cuyo estado plegado no cierra —el fixture `non_rigid`
    ///    da un 27.9 %— eso no es un anclaje sino un papel roto, y anclar ahí
    ///    sería perseguir una forma imposible.
    pub fn begin_refinement(&mut self, cp: &CreasePattern) -> bool {
        if self.refining.is_some() || self.building.is_some() {
            return false;
        }
        let Some(actual) = self.fold_distortion() else {
            return false;
        };
        if actual <= DISTORTION_WARNING {
            return false; // ya es bueno: no se toca lo que funciona
        }
        let Some(t) = self.trajectory.as_ref() else {
            return false;
        };
        if t.frames.len() < 3 {
            return false; // sin imágenes intermedias no hay banda que relajar
        }
        // El anclaje plegado, y la comprobación de que lo es.
        let objetivo: Vec<f64> = cp
            .creases
            .iter()
            .map(|c| match c.assignment {
                crate::cp::CreaseAssignment::Mountain => -std::f64::consts::PI,
                crate::cp::CreaseAssignment::Valley => std::f64::consts::PI,
                _ => 0.0,
            })
            .collect();
        let plegado = crate::bar_hinge::reconstruct_positions(cp, &objetivo);
        if plegado.len() != self.state.positions.len()
            || max_bar_strain(&plegado, &self.state.bars) > ANCHOR_TOLERANCE
        {
            return false;
        }
        // La referencia a batir es el PICO del recorrido entero, no su extremo.
        // `fold_distortion` mide el extremo —que es el número que ve el usuario—
        // y sirve para decidir SI merece la pena refinar, pero compararlo contra
        // el máximo de la banda sería comparar dos cosas distintas: la banda
        // saldría siempre perdiendo y se descartaría siempre. (Pasó: el
        // waterbomb 2×2 refinaba entero y se tiraba, 3.80 % -> 3.80 %.)
        let baseline =
            t.frames.iter().map(|p| max_bar_strain(p, &self.state.bars)).fold(0.0_f64, f64::max);
        // Banda inicial = el recorrido que ya hay, con el último cambiado por el
        // anclaje. Y el arranque importa MÁS que el método: partiendo de una
        // interpolación lineal entre plano y plegado la cuerda se queda en un
        // 51–77 % de estirado, porque el estado plegado tiene las capas apiladas
        // y la recta que lleva hasta él aplasta el papel. Desde un camino real,
        // converge.
        let mut band = t.frames.clone();
        *band.last_mut().expect("hay fotogramas") = plegado;
        self.refining = Some(BandRefine {
            band,
            bending: self.hinges.iter().filter(|h| h.kind == HingeKind::Bending).cloned().collect(),
            pass: 0,
            next: 1,
            baseline,
            mejor: baseline,
            la_mejor: Vec::new(),
            al_abrir_ventana: baseline,
            stalled: 0,
            original: t.frames.clone(),
            newton_ws: Default::default(),
        });
        self.band_newton_stats = crate::newton_fold::NewtonStats::default();
        if self.band_profile.is_some() {
            self.band_profile = Some(BandProfile::default());
        }
        true
    }

    /// ¿Hay un refinado en marcha?
    pub fn is_refining(&self) -> bool {
        self.refining.is_some()
    }

    /// Cómo terminó el último afinado. `None` mientras no haya terminado
    /// ninguno — negarse a arrancar NO es un desenlace: no se calculó nada.
    pub fn last_refinement(&self) -> Option<RefinementOutcome> {
        self.last_refinement
    }

    /// Fracción del refinado ya hecha, en `[0, 1]`. `None` si no hay ninguno.
    pub fn refinement_progress(&self) -> Option<f64> {
        let r = self.refining.as_ref()?;
        let por_pasada = (r.band.len().saturating_sub(2)).max(1) as f64;
        let hechas = r.pass as f64 + (r.next.saturating_sub(1) as f64 / por_pasada);
        Some((hechas / BAND_PASSES as f64).clamp(0.0, 1.0))
    }

    /// Relaja UNA imagen de la banda con el relajador elegido
    /// ([`Self::band_relaxer`]) y devuelve las posiciones relajadas (y, con
    /// Newton, el informe de la muestra). El resto de `refine_step` —quitar la
    /// tangente y auditar con la CCD— es común a los dos.
    ///
    /// `Xpbd` es el cuerpo que `refine_step` tenía en línea, VERBATIM: la huella
    /// de la NEB (`neb_huella_test`) lo certifica bit a bit. `Newton` resuelve
    /// una muestra con solo las bisagras de flexión (`bending`: sin objetivo de
    /// pliegue), `γ = 0` (la inercia ancla la imagen a SÍ MISMA, no a una
    /// predicción), los ángulos desenvueltos reseteados por imagen (cada imagen
    /// es un estado independiente, no la siguiente muestra de un recorrido) y la
    /// barrera de [`BandRelaxer::Newton`]. El `ws` sobrevive entre imágenes.
    fn relax_band_image(
        &self,
        image: &[Point3<f64>],
        bending: &[Hinge],
        ws: &mut crate::newton_fold::NewtonWorkspace,
        mut prof: Option<&mut BandProfile>,
    ) -> (Vec<Point3<f64>>, Option<crate::newton_fold::SampleReport>) {
        let mut est = PhysicsState {
            positions: image.to_vec(),
            velocities: vec![Vector3::zeros(); self.state.masses.len()],
            masses: self.state.masses.clone(),
            bars: self.state.bars.clone(),
        };
        match self.band_relaxer {
            BandRelaxer::Xpbd => {
                let params = IntegratorParams {
                    // CUASI-ESTÁTICO: no se simula un movimiento, se proyecta una forma.
                    damping: 0.0,
                    isometry_passes: 1,
                    ..self.integrator
                };
                let c = prof.is_some().then(std::time::Instant::now);
                let contacts = active_contacts(&self.mesh, &est.positions, self.contact_thickness);
                if let (Some(c), Some(p)) = (c, prof.as_deref_mut()) {
                    p.xpbd_contactos += c.elapsed();
                }
                let c = prof.is_some().then(std::time::Instant::now);
                for _ in 0..BAND_SWEEPS {
                    for v in est.velocities.iter_mut() {
                        *v = Vector3::zeros();
                    }
                    xpbd_step_with_contacts(
                        &mut est,
                        bending,
                        &self.material,
                        &params,
                        &self.pinned,
                        0.0,
                        &contacts,
                        self.contact_thickness,
                    );
                }
                if let (Some(c), Some(p)) = (c, prof) {
                    p.xpbd_barridos += c.elapsed();
                }
                (est.positions, None)
            }
            BandRelaxer::Newton(barrera) => {
                let params = crate::newton_fold::NewtonParams {
                    inertia_carry: 0.0,
                    barrier: Some(barrera),
                    band_image: true,
                    grad_tol: BAND_GRAD_TOL,
                    ..self.newton_params
                };
                ws.theta_prev.clear();
                let informe = crate::newton_fold::solve_sample(
                    &mut est,
                    bending,
                    &self.material,
                    &self.mesh,
                    &self.ccd,
                    self.safety,
                    &self.pinned,
                    0.0,
                    &params,
                    &crate::newton_fold::targets::FoldTargets::Uniform,
                    ws,
                );
                (est.positions, Some(informe))
            }
        }
    }

    /// Un trocito de refinado: relaja UNA imagen. Al completar la pasada,
    /// redistribuye la banda y, si ya se agotaron las pasadas, decide.
    fn refine_step(&mut self) {
        let Some(mut r) = self.refining.take() else {
            return;
        };
        // Perfil: se saca de `self` para poder pasarlo a `relax_band_image(&self)`.
        let mut perfil = self.band_profile.take();
        let t_paso = perfil.is_some().then(std::time::Instant::now);
        if perfil.is_some() && r.newton_ws.timers.is_none() {
            r.newton_ws.timers = Some(Default::default());
        }
        let ultima = r.band.len() - 1;
        let i = r.next;

        // TANGENTE de la banda en esta imagen.
        let resta = |a: &[Point3<f64>], b: &[Point3<f64>]| -> Vec<Vector3<f64>> {
            a.iter().zip(b).map(|(p, q)| p - q).collect()
        };
        let norma =
            |v: &[Vector3<f64>]| -> f64 { v.iter().map(|x| x.norm_squared()).sum::<f64>().sqrt() };
        let bruta = resta(&r.band[i + 1], &r.band[i - 1]);
        let tn = norma(&bruta);
        let tau: Vec<Vector3<f64>> = if tn > 0.0 {
            bruta.iter().map(|v| v / tn).collect()
        } else {
            vec![Vector3::zeros(); r.band[i].len()]
        };

        // FUERZA REAL: un tramo de relajación sobre la variedad rígida —barras
        // duras y paneles planos, SIN objetivo de pliegue—, con los contactos
        // puestos para que respete el grosor del papel. Ver [`Self::relax_band_image`].
        let t_relaja = perfil.is_some().then(std::time::Instant::now);
        let (relajada, informe) =
            self.relax_band_image(&r.band[i], &r.bending, &mut r.newton_ws, perfil.as_mut());
        if let (Some(c), Some(p)) = (t_relaja, perfil.as_mut()) {
            p.relajacion += c.elapsed();
            p.imagenes += 1;
        }
        if let Some(inf) = informe {
            self.band_newton_stats.record(&inf);
        }

        // Se le QUITA la componente tangencial: sin eso la imagen resbala por la
        // banda hacia el mínimo más cercano —el plano o el plegado— y las 121
        // acaban amontonadas en los dos extremos con el medio vacío. La
        // perpendicular es lo que las mantiene repartidas, y es lo que aquí
        // sustituye a la reparametrización por longitud de arco.
        let desplazamiento = resta(&relajada, &r.band[i]);
        let paralela: f64 = desplazamiento.iter().zip(&tau).map(|(d, t)| d.dot(t)).sum();
        let propuesta: Vec<Point3<f64>> = r.band[i]
            .iter()
            .zip(desplazamiento.iter().zip(&tau))
            .map(|(p, (d, t))| p + (d - t * paralela))
            .collect();

        // Y el paso lo AUDITA LA CCD, que es el punto entero de hacerlo así: un
        // desplazamiento es un MOVIMIENTO y la CCD sabe frenarlo. Ver
        // [`BandRefine`] para qué se probó antes y por qué no valía.
        let mut estado = PhysicsState {
            positions: r.band[i].clone(),
            velocities: vec![Vector3::zeros(); self.state.masses.len()],
            masses: self.state.masses.clone(),
            bars: self.state.bars.clone(),
        };
        let t_ccd = perfil.is_some().then(std::time::Instant::now);
        advance_with_ccd(&mut estado, &self.mesh, &propuesta, &self.ccd, self.safety);
        if let (Some(c), Some(p)) = (t_ccd, perfil.as_mut()) {
            p.ccd += c.elapsed();
        }
        r.band[i] = estado.positions;

        r.next += 1;
        if r.next >= ultima {
            r.next = 1;
            r.pass += 1;
            // ¿Sigue mejorando? Se mide sobre una VENTANA de pasadas, no pasada
            // a pasada, y la diferencia no es cosmética: la mejora por pasada
            // ronda el 0.5 % y cualquier umbral per-pasada cae justo encima del
            // ruido. Con uno así el waterbomb 3×3 se paraba a las 46 pasadas y
            // salía con un 8.52 % de pico — mientras que el 4×4, que es MÁS
            // grande, llegaba a las 300 y terminaba en 2.69 %. Un detector que
            // castiga al mediano y deja pasar al grande está mal calibrado, no
            // está detectando nada.
            let t_peor = perfil.is_some().then(std::time::Instant::now);
            let peor =
                r.band.iter().map(|p| max_bar_strain(p, &self.state.bars)).fold(0.0_f64, f64::max);
            if let (Some(c), Some(p)) = (t_peor, perfil.as_mut()) {
                p.pasada_estirado += c.elapsed();
            }
            // CADA VENTANA se guarda una candidata, ya reparada y comprobada.
            //
            // Guardar simplemente «la de menor estirado» no vale, y está medido:
            // la banda de menor estirado puede ser una que se atraviesa y que la
            // reparación no salva, mientras que una anterior, algo peor pero
            // LIMPIA, sí servía. El waterbomb 3×3 mejora hasta la pasada 80
            // (7.87 %) y a partir de ahí se degrada; dejándolo llegar a las 300
            // sin esto, la banda final se rechazaba entera y el usuario se
            // quedaba con su 12.67 % después de pagar dieciocho segundos.
            //
            // Comprobar cuesta —es cuadrático en triángulos— y por eso se hace
            // una vez por ventana y no por pasada.
            if r.pass % BAND_STALL_WINDOW == 0 {
                let t_rep = perfil.is_some().then(std::time::Instant::now);
                let mut candidata = r.band.clone();
                repair_band(&self.mesh, &mut candidata, &r.original);
                if let (Some(c), Some(p)) = (t_rep, perfil.as_mut()) {
                    p.ventana_reparacion += c.elapsed();
                }
                let t_chk = perfil.is_some().then(std::time::Instant::now);
                let limpia = !band_interior_self_intersects(&self.mesh, &candidata);
                let suyo = candidata
                    .iter()
                    .map(|p| max_bar_strain(p, &self.state.bars))
                    .fold(0.0_f64, f64::max);
                if let (Some(c), Some(p)) = (t_chk, perfil.as_mut()) {
                    p.ventana_chequeo += c.elapsed();
                }
                if limpia && suyo < r.mejor {
                    r.mejor = suyo;
                    r.la_mejor = candidata;
                }
                if r.mejor >= r.al_abrir_ventana * BAND_STALL_MARGIN {
                    r.stalled += 1; // esta ventana no ganó lo suficiente
                } else {
                    r.stalled = 0;
                }
                r.al_abrir_ventana = r.mejor;
            }
            let _ = peor;
        }
        if let (Some(c), Some(p)) = (t_paso, perfil.as_mut()) {
            p.pasos += c.elapsed();
            p.newton = r.newton_ws.timers.unwrap_or_default();
        }
        self.band_profile = perfil;
        if r.pass >= BAND_PASSES || r.stalled >= BAND_STALL_WINDOWS {
            let t_cierre = self.band_profile.is_some().then(std::time::Instant::now);
            self.finish_refinement(r);
            if let (Some(c), Some(p)) = (t_cierre, self.band_profile.as_mut()) {
                p.cierre += c.elapsed();
            }
        } else {
            self.refining = Some(r);
        }
    }

    /// Cierra el refinado: adopta la banda SOLO si de verdad mejora, y si no la
    /// tira.
    ///
    /// Las dos condiciones son duras y por motivos distintos:
    ///
    /// - **Menos estirado que el recorrido de partida**, con margen. Sin esto, un
    ///   método que no converge de forma monótona podría dejar el resultado peor
    ///   que como estaba, y eso no se le hace a nadie.
    /// - **Sin autopenetración**, comprobado con Möller sobre TODA la banda. El
    ///   recorrido que se enseña no se atraviesa a sí mismo, y esa garantía no se
    ///   negocia por unos puntos de estirado. Se comprueba aquí y no durante el
    ///   refinado porque es una decisión de una sola vez al final de un trabajo
    ///   largo.
    fn finish_refinement(&mut self, mut r: BandRefine) {
        self.refining = None;
        // Se adopta la mejor CANDIDATA —ya reparada y comprobada limpia en su
        // ventana—, no la última banda: ver [`Self::refine_step`].
        //
        // Y CADA salida deja dicho por qué, incluidas las que no adoptan nada:
        // el afinado corre en segundo plano y tirar el propio trabajo en
        // silencio deja al usuario sin poder distinguir «no hacía falta» de «se
        // calculó una mejora y no se adoptó». Ver [`RefinementOutcome`].
        if r.la_mejor.is_empty() {
            self.last_refinement = Some(RefinementOutcome::NoCleanBand { antes: r.baseline });
            return;
        }
        // Y aquí ya no hay nada que decidir: `mejor` arranca valiendo `baseline` y
        // solo se mueve cuando una candidata LIMPIA lo baja, así que tener
        // candidata es tener mejora. El juicio va después de reparar, que es
        // cuando se sabe con qué banda se está tratando de verdad.
        r.band = std::mem::take(&mut r.la_mejor);
        // REPARACIÓN LOCAL antes de juzgar. Tras el refinado quedan unas pocas
        // imágenes sucias —tres de 121 en el waterbomb 2×2, y las tres pegadas
        // al anclaje, donde el papel está casi plegado del todo y las capas se
        // rozan—. Tirar una banda que baja el estirado del 11.55 % al 2.38 % por
        // tres imágenes de ciento veintiuna sería un despilfarro.
        //
        // MISMA reparación que en cada ventana, no una copia: ver [`repair_band`].
        // Aquí `la_mejor` ya se movió a `r.band`, así que el original es la única
        // otra banda que se sabe limpia y va como último recurso. En la práctica
        // esto no encuentra nada —`la_mejor` se comprobó limpia al guardarla—,
        // pero la garantía de no-penetración no se apoya en ese razonamiento.
        repair_band(&self.mesh, &mut r.band, &r.original);

        // Y solo entonces se juzga. Si algo sigue sucio, la banda no entra.
        if band_interior_self_intersects(&self.mesh, &r.band) {
            self.last_refinement = Some(RefinementOutcome::NoCleanBand { antes: r.baseline });
            return;
        }
        // La reparación puede haber deshecho parte de la ganancia: se vuelve a
        // pesar, porque la promesa es sobre lo que se adopta, no sobre lo que se
        // calculó.
        let peor =
            r.band.iter().map(|p| max_bar_strain(p, &self.state.bars)).fold(0.0_f64, f64::max);
        if !band_is_worth_adopting(r.baseline, peor) {
            self.last_refinement =
                Some(RefinementOutcome::NotWorthIt { antes: r.baseline, mejor: peor });
            return;
        }
        self.last_refinement =
            Some(RefinementOutcome::Adopted { antes: r.baseline, despues: peor });
        if let Some(t) = self.trajectory.as_mut() {
            t.samples = r.band.len() - 1;
            t.frames = r.band;
        }
        self.sample_trajectory();
    }

    /// Copia a la geometría visible la forma que la trayectoria asigna al
    /// progreso actual. Sin trayectoria no hace nada.
    fn sample_trajectory(&mut self) {
        if let Some(t) = &self.trajectory {
            t.write_into(self.fold_progress, &mut self.state.positions);
            for v in self.state.velocities.iter_mut() {
                *v = Vector3::zeros();
            }
        }
    }

    /// Un paso de simulación: integra XPBD sobre una copia y ACEPTA el resultado
    /// solo hasta donde la CCD lo garantiza sin autopenetración. En `Full` adopta
    /// las velocidades integradas; en `Partial` la parada inelástica ya las
    /// anuló; en `Rejected` el estado queda intacto.
    ///
    /// `fold_scale` es hacia cuánto del plegado se empuja, y va SUELTO en vez de
    /// leerse de `self.fold_progress` porque el constructor del recorrido avanza
    /// por su cuenta, sin tocar el mando del usuario.
    fn integrate_once(&mut self, fold_scale: f64) -> StepOutcome {
        let mut proposed = self.state.clone();
        // Los contactos se buscan UNA VEZ por paso, no por subpaso: el
        // broad-phase cuesta lo mismo que la propia CCD y las capas no cambian
        // de vecino en un subpaso. Los pares se resuelven en todos los subpasos
        // con su geometría recalculada, que es donde sí importa la frescura.
        let contacts = active_contacts(&self.mesh, &self.state.positions, self.contact_thickness);
        xpbd_step_with_contacts(
            &mut proposed,
            &self.hinges,
            &self.material,
            &self.integrator,
            &self.pinned,
            fold_scale,
            &contacts,
            self.contact_thickness,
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
        // CALCULANDO EL RECORRIDO = queda trabajo, y del importante. Si esto
        // dijera «asentada», el visor cortaría su bucle y el recorrido no se
        // terminaría NUNCA: el mando se quedaría gobernando para siempre el
        // trocito que se calculó al construir la sesión.
        if self.building.is_some() {
            return false;
        }
        // REFINANDO = queda trabajo, por el mismo motivo: el visor corta su
        // bucle en cuanto esto dice «asentada», y la banda no avanzaría nunca.
        if self.refining.is_some() {
            return false;
        }
        // ANIMANDO = nunca asentada. El ciclo no termina: al llegar a un extremo
        // da la vuelta, así que siempre hay recorrido por delante. Antes esto
        // decía `&& self.fold_progress < 1.0`, que era correcto cuando la
        // animación paraba en «plegado»; con el bucle, ese `&&` la habría dejado
        // congelada justo en el extremo en el que va a dar la vuelta.
        if self.is_animating() {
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
        // Y ya está: con presupuesto pendiente, NO está asentada.
        //
        // Aquí había además un criterio de VELOCIDAD —«si el papel apenas se
        // mueve, dalo por asentado»— y era el equivocado, porque confunde dos
        // estados que no se parecen en nada: el papel que ya adoptó su forma y
        // el que TODAVÍA NO HA EMPEZADO A MOVERSE.
        //
        // Una sesión recién creada tiene las velocidades a cero, y
        // `set_fold_progress` cambia el objetivo sin tocarlas: el papel sigue
        // quieto un instante porque aún no le ha dado tiempo a reaccionar. Como
        // el visor pregunta `is_settled()` ANTES de cada paso y corta si es
        // cierto, ese instante bastaba para que no diera NI UN PASO. Efecto
        // medido: **mover el mando de plegado no hacía absolutamente nada**. La
        // animación sí funcionaba, y solo por accidente — `is_animating()` sale
        // antes de llegar hasta aquí—, de ahí que plegar con el botón fuera y
        // con el mando no.
        //
        // Ese criterio solo servía para parar ANTES de agotar el presupuesto
        // cuando la forma converge rápido. Se paga con hasta
        // `RELAX_STEPS_AFTER_CHANGE` pasos por cambio —unos once frames a ocho
        // pasos por frame, dos décimas— y a cambio el mando responde SIEMPRE.
        // La garantía que de verdad importaba, la de TERMINACIÓN, nunca fue suya
        // sino de `pending_relax`, y esa sigue intacta: en reposo el presupuesto
        // llega a cero y no se integra nada.
        false
    }

    /// ¿Se agotó el presupuesto sin que el papel llegara a quedarse quieto? Es
    /// la señal de que la asignación M/V pide una forma que no existe.
    pub fn gave_up_relaxing(&self) -> bool {
        self.pending_relax == 0 && !self.motion_is_negligible()
    }

    /// Movimiento por paso despreciable frente al tamaño del papel.
    fn motion_is_negligible(&self) -> bool {
        let scale = self.state.bars.iter().map(|b| b.rest_length).fold(f64::INFINITY, f64::min);
        if !scale.is_finite() || scale <= 0.0 {
            return true;
        }
        let max_speed = self.state.velocities.iter().map(|v| v.norm()).fold(0.0, f64::max);
        max_speed * self.integrator.dt < scale * SETTLED_MOTION_RATIO
    }

    /// Fija el plegado a una fracción concreta `[0, 1]` y detiene el avance
    /// automático: es el control MANUAL (la rueda), análogo a la posición
    /// fraccional sobre la trayectoria rígida.
    pub fn set_fold_progress(&mut self, progress: f64) {
        self.fold_progress = progress.clamp(0.0, 1.0);
        self.fold_rate = 0.0;
        // Tomar el mando deja el ciclo en el sentido natural: si luego se pide
        // animar, empieza PLEGANDO desde donde el usuario lo dejó.
        self.fold_direction = 1.0;
        if self.trajectory.is_some() {
            // La forma es FUNCIÓN del mando: se adopta AQUÍ MISMO, entera y
            // exacta. Nada que relajar, nada que perseguir, y por tanto nada
            // que dependa de por dónde veníamos: subir y bajar el mando recorre
            // los mismos fotogramas en un sentido y en el otro.
            self.pending_relax = 0;
            self.sample_trajectory();
        } else {
            self.pending_relax = RELAX_STEPS_AFTER_CHANGE;
        }
    }

    /// Arranca o detiene la ANIMACIÓN del plegado. `true` la pone en marcha
    /// desde donde esté; `false` la detiene y deja el control a la rueda.
    ///
    /// La animación RECORRE EL PLEGADO EN BUCLE (0 → 1 → 0 → …), no una pasada
    /// que acaba y se queda quieta. Al detenerla, el papel se queda en el punto
    /// del recorrido en que estaba y el mando toma el control desde ahí: parar
    /// no es rebobinar.
    pub fn set_animating(&mut self, animating: bool) {
        self.fold_rate = if animating { FOLD_RATE_PER_SECOND } else { 0.0 };
        if animating {
            // Si estaba justo en el tope, arranca DESPLEGANDO: quedarse pegado
            // al extremo dando pasos que no avanzan sería una animación quieta.
            if self.fold_progress >= 1.0 {
                self.fold_direction = -1.0;
            } else if self.fold_progress <= 0.0 {
                self.fold_direction = 1.0;
            }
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

    /// Cuánto se DEFORMA el papel al plegarlo del todo, como fracción de la
    /// longitud de reposo de la barra que peor lo pasa. `None` mientras el
    /// recorrido no esté calculado.
    ///
    /// # Qué mide esto EXACTAMENTE, que es donde me equivoqué
    ///
    /// Mide **cuánto se aleja de isométrico el resultado de ESTA simulación**.
    /// Nada más. En particular NO dice que el patrón carezca de forma plegada,
    /// que es lo que este comentario afirmaba antes y es falso.
    ///
    /// El contraejemplo es directo: un Miura-ori 4×2 de libro, con la asignación
    /// clásica, lo pliega `bar_hinge_solve` hasta 171° con **0.00 %** de
    /// deformación — la forma existe y está demostrada— y esta simulación
    /// termina con un **4.95 %**. Cuando esto marca alto, lo que hay delante es
    /// un papel que el solver no supo plegar; si además el patrón se puede
    /// plegar o no, esto no lo sabe.
    ///
    /// Sigue siendo útil, y por eso está: le dice a quien mira que la figura de
    /// la pantalla NO es una forma que ese papel pueda adoptar, sino una
    /// aproximación deformada. Callarlo sería enseñar una mentira bonita.
    ///
    /// # Por qué al FINAL del recorrido y no el máximo
    ///
    /// Porque el máximo no distingue. Una figura que la simulación SÍ pliega
    /// pasa por un bache a mitad de camino —el waterbomb 1×1 llega al 6.9 %
    /// hacia el 60 % del recorrido— y VUELVE a cero: el papel atraviesa un sitio
    /// estrecho y sale. Las que no, suben y se quedan arriba:
    ///
    /// | patrón           | 10 % | 60 % | **100 %** |
    /// |------------------|------|------|-----------|
    /// | waterbomb 1×1    | 0.2  | 6.9  | **0.0**   |
    /// | Miura editor 2×2 | 0.1  | 6.3  | **0.1**   |
    /// | waterbomb 3×3    | 0.4  | 6.4  | **8.5**   |
    /// | Miura editor 3×3 | 0.2  | 4.8  | **13.7**  |
    ///
    /// # Con qué NO se corresponde
    ///
    /// Con que el patrón sea plegable. Creí que sí —la correlación con
    /// `bar_hinge_solve` parecía exacta— y estaba comparando mal: el solver
    /// rígido se detenía en los ±90° que el patrón declaraba, no en el plegado
    /// completo. Pidiéndole que llegue a 171°, un Miura 4×2 de libro PLIEGA con
    /// 0.00 % mientras esta simulación se queda en 4.95 %.
    ///
    /// Lo que sí se sostiene es la frontera del NÚMERO DE VÉRTICES INTERIORES:
    /// con uno solo la simulación acierta siempre (0.0–0.2 %), con más de uno
    /// falla (6.5–13.7 %) — y falla igual con la asignación de libro que con la
    /// de los generadores, así que tampoco es cosa de la asignación.
    ///
    /// # CUÁNTO de esto es irreducible
    ///
    /// Parte no lo es en absoluto, y parte no se puede quitar de ninguna manera.
    /// La frontera se mide apretando la isometría (`isometry_passes` a 1, 10, 50
    /// y 200) y viendo qué se paga por cada punto de estirado que se quita:
    ///
    /// | patrón        | iso=1        | iso=10       | iso=50       | iso=200      |
    /// |---------------|--------------|--------------|--------------|--------------|
    /// | waterbomb 3×3 | 12.7 % / 66  | 11.3 % / 62  | 7.9 % / 54   | 4.2 % / 47   |
    /// | waterbomb 2×2 | 3.8 % / 82   | 7.1 % / 84   | 4.9 % / 83   | 4.4 % / 58   |
    /// | `non_rigid`   | 9.0 % / 98   | 9.0 % / 97   | 8.9 % / 99   | 3.7 % / 76   |
    ///
    /// (estirado / cierre medio en %). **Ni con 200 pasadas llega a cero**: no
    /// hay un techo que alcanzar, hay una FRONTERA — cada punto de estirado que
    /// se quita se paga en cierre.
    ///
    /// Y hay una razón geométrica detrás, que se cuenta sin simular:
    /// [`bar_hinge::intermediate_fold_ceiling`](crate::bar_hinge::intermediate_fold_ceiling)
    /// dice cuántos pliegues puede tener este patrón a medio doblar a la vez sin
    /// estirar el papel. Para el waterbomb 3×3 son 30 de 48, un 62 %. Pedirle el
    /// 100 % —que es lo que hace [`directed_fold_target`]— es pedir que el papel
    /// se estire, y esto mide cuánto le cuesta obedecer.
    ///
    /// # Lo que se probó para quitarlo, y no sirvió
    ///
    /// La **continuación invertida**: anclar el recorrido en el estado plegado,
    /// que es isométrico exacto —`reconstruct_positions` a ±π da 0.000 % de
    /// estirado y cero penetraciones en los tres waterbomb— y desdoblar hacia el
    /// plano. La idea es buena y la literatura la respalda (An, Benbernou,
    /// Demaine y Rus, *Robotica* 29(1), 2011: desdoblar converge mejor que
    /// plegar). Aquí se estrella contra dos muros medidos:
    ///
    /// 1. **La CCD congela el estado plegado.** Con las capas apiladas todo cae
    ///    dentro de su umbral y `advance_with_ccd` devuelve `toi = 0` en todos
    ///    los pasos: 968 frenazos de 968. Ojo, poner `contact_thickness = 0` no
    ///    basta — apaga el constraint, no la CCD.
    /// 2. **El estado plegado es TAMBIÉN una singularidad.** Saltándose la CCD,
    ///    la cinemática se mueve, y cada continuación resulta ser buena SOLO
    ///    CERCA DE SU ANCLA. Sobre el waterbomb 3×3, estirado a lo largo del
    ///    mando (0 % → 100 %):
    ///
    ///    | recorrido | 0 %  | 40 % | 80 %  | 100 %    |
    ///    |-----------|------|------|-------|----------|
    ///    | de ida    | 0.02 | 3.23 | 9.18  | **12.67**|
    ///    | invertido | 1.68 | 7.38 | 22.67 | **5.65** |
    ///
    ///    El invertido mejora mucho el extremo (12.67 → 5.65 %, y el cierre de
    ///    66 a 91) pero destroza el camino y no aterriza plano: se queda con un
    ///    16 % de cierre con el mando a cero.
    ///
    /// Corolario: pegar las dos mitades TAMPOCO sirve — medido, la invertida es
    /// peor que la de ida en todos los puntos salvo el 100 %. Lo que el dato
    /// pide es anclar los DOS extremos a la vez, y eso se probó también.
    ///
    /// # La BANDA con los dos extremos anclados (NEB / método de la cuerda)
    ///
    /// Una cadena de 121 imágenes con los extremos fijos —el plano y el estado
    /// plegado isométrico exacto—; cada imagen se relaja sobre la variedad
    /// rígida (barras y flexión de panel, SIN objetivo de pliegue: los ángulos
    /// de crease quedan libres) y luego se redistribuyen por longitud de arco.
    /// Es el método de la cuerda de E, Ren y Vanden-Eijnden, que evita las
    /// tangentes y la constante de muelle del NEB clásico.
    ///
    /// **Funciona. Es lo primero que baja el estirado de verdad Y cierra el
    /// papel:**
    ///
    /// | patrón        | hoy (pico / cierre final) | con banda   |
    /// |---------------|---------------------------|-------------|
    /// | waterbomb 2×2 | 11.4 % / 82 %             | **1.7 % / 100 %** |
    /// | waterbomb 3×3 | 13.6 % / 66 %             | **7.4 % / 100 %** |
    ///
    /// Y el perfil sale suave y monótono, que es la otra mitad de lo que se
    /// quería.
    ///
    /// ## Por qué NO está puesto
    ///
    /// **Por el precio.** 5.0 s el 2×2 y 9–10 s el 3×3 en release NATIVO, contra
    /// los ~0.1–0.5 s que cuesta hoy el recorrido. Treinta veces más, y en wasm
    /// hay que multiplicar otra vez.
    ///
    /// Y no se puede recortar: barriendo seis repartos distintos de esfuerzo
    /// (60×60, 20×180, 10×120, 5×240, 60×20, 20×60), **la calidad depende solo
    /// del trabajo TOTAL** —sweeps × iteraciones— y no de cómo se reparta. Los
    /// seis caen exactamente en dos grupos según su producto. No hay atajo.
    ///
    /// ## Y lo que lo descarta como refinado incremental
    ///
    /// Que **no es monótono**. El waterbomb 3×3 EMPEORA antes de mejorar: parte
    /// de 13.6 %, sube a 33.4 % a las cuatro iteraciones, y no vuelve a bajar de
    /// donde estaba hasta pasadas cuarenta. Repartir la banda entre frames —que
    /// es como se reparte hoy el recorrido— le enseñaría al usuario un papel que
    /// se deforma más cuanto más espera.
    ///
    /// ## Dos cosas que sí se aprendieron, por si se retoma
    ///
    /// 1. **La banda inicial importa más que el método.** Arrancando por
    ///    interpolación lineal entre plano y plegado, la cuerda se queda en
    ///    51–77 % de estirado: el estado plegado tiene las capas apiladas y la
    ///    recta que lleva hasta él aplasta el papel. Arrancando desde el
    ///    recorrido de ida que ya existe, converge.
    /// 2. **El esfuerzo rinde donde duele.** Refinando solo el último 30 % de la
    ///    banda, el 3×3 llega a 7.44 % en 9.1 s — mejor que refinarla entera
    ///    (10.88 % en 10.3 s). El daño está concentrado al final del recorrido.
    ///
    /// El camino que quedaría abierto es refinar en SEGUNDO PLANO sobre una
    /// tabla aparte y cambiarla de golpe al converger: la no-monotonía deja de
    /// verse porque no se enseña nada a medias. Es trabajo de arquitectura del
    /// visor, no de este módulo.
    pub fn fold_distortion(&self) -> Option<f64> {
        let t = self.trajectory.as_ref()?;
        if self.building.is_some() {
            return None;
        }
        let mut pos = self.state.positions.clone();
        t.write_into(1.0, &mut pos);
        Some(max_bar_strain(&pos, &self.state.bars))
    }
}

/// Repara en local las imágenes que acabaron atravesándose, retrocediendo hacia
/// el VECINO LIMPIO más cercano de la propia banda.
///
/// Tras el refinado quedan unas pocas sucias —pegadas al anclaje, donde el papel
/// está casi plegado del todo y las capas se rozan—. Tirar una banda que baja el
/// estirado del 11.55 % al 2.38 % por tres imágenes de ciento veintiuna sería un
/// despilfarro: se bisecciona entre la refinada y la de retroceso hasta que deja
/// de atravesarse. Lo que se pierde es la mejora en esa imagen, no en la banda.
///
/// # Por qué el vecino, y no el fotograma original
///
/// Porque **retroceder al estado limpio más LEJANO convierte un fallo local en
/// una regresión global**, y eso tenía clavado al waterbomb 3×3.
///
/// Se retrocedía al fotograma ORIGINAL —el del recorrido sin refinar—, que es el
/// punto limpio más lejano y más deformado que existe. Medido: según la banda
/// mejoraba, sus imágenes 117 y 118 se ensuciaban, y repararlas contra un
/// original al 13.8 % inyectaba más estirado del que la banda entera había
/// ganado:
///
/// | pasada | banda sin reparar | tras reparar | sucias     |
/// |--------|-------------------|--------------|------------|
/// | 80     | 8.76 %            | 8.76 %       | [118]      |
/// | 100    | 8.48 %            | **10.56 %**  | [118]      |
/// | 200    | 6.91 %            | **12.02 %**  | [117, 118] |
/// | 300    | 6.65 %            | **12.19 %**  | [117, 118] |
///
/// Cuanto MEJOR se ponía la banda, MÁS daño hacía la reparación: la candidata
/// salía peor que la de la pasada 80, la mejor se congelaba ahí y el detector de
/// atasco paraba, con razón. El waterbomb 4×4 no lo sufría porque ninguna de sus
/// imágenes llega a ensuciarse (`sucias []` en las quince ventanas), y eso era lo
/// único que separaba a los dos casos.
///
/// Con el vecino, medido: `post == pre` en TODAS las ventanas del 2×2 y del 3×3
/// —la reparación deja de hacer daño— y los cinco waterbomb salen idénticos.
///
/// # Dos decisiones que no son evidentes
///
/// - **Los ANCLAJES no valen como destino.** El de la punta es el papel plegado
///   del todo y el de la cabeza es el papel PLANO: retroceder ahí sería tirar el
///   recorrido entero por una imagen. Solo cuentan vecinos interiores.
/// - **La máscara de sucias se calcula UNA vez, al entrar.** Así el resultado no
///   depende del orden en que se recorren las imágenes, y el coste sigue siendo
///   una comprobación por imagen —lo mismo que costaba antes—. Buscar el vecino
///   preguntando `self_intersects` por cada imagen sucia multiplicaba el afinado
///   del 4×4 por 2.4 (de 31 s a 78 s, medido).
///
/// `referencia` es el último recurso, para cuando no hay ningún vecino interior
/// limpio; el llamante la garantiza limpia.
fn repair_band(
    mesh: &CollisionMesh,
    band: &mut [Vec<Point3<f64>>],
    referencia: &[Vec<Point3<f64>>],
) {
    if band.len() < 3 {
        return; // solo anclajes: no hay nada que el refinado haya movido
    }
    let ultimo = band.len() - 1;
    let sucia: Vec<bool> =
        (0..band.len()).map(|i| i > 0 && i < ultimo && self_intersects(mesh, &band[i])).collect();
    if !sucia.iter().any(|&x| x) {
        return;
    }
    for i in 1..ultimo {
        if !sucia[i] {
            continue;
        }
        // El vecino interior limpio más cercano; a igual distancia, el de antes.
        let izq = (1..i).rev().find(|&j| !sucia[j]);
        let der = ((i + 1)..ultimo).find(|&j| !sucia[j]);
        let vecino = match (izq, der) {
            (Some(a), Some(b)) => Some(if i - a <= b - i { a } else { b }),
            (a, b) => a.or(b),
        };
        let limpia = match vecino {
            Some(j) => band[j].clone(),
            None => match referencia.get(i) {
                Some(r) => r.clone(),
                None => continue,
            },
        };
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64); // 0 = retroceso, 1 = refinada
        let mut mejor = limpia.clone();
        for _ in 0..BAND_REPAIR_STEPS {
            let t = 0.5 * (lo + hi);
            let mezcla: Vec<Point3<f64>> =
                limpia.iter().zip(&band[i]).map(|(a, b)| a + (b - a) * t).collect();
            if self_intersects(mesh, &mezcla) {
                hi = t;
            } else {
                lo = t;
                mejor = mezcla;
            }
        }
        band[i] = mejor;
    }
}

/// ¿Se atraviesa alguna de las imágenes que el refinado PUEDE mover?
///
/// Los dos extremos quedan fuera A PROPÓSITO, y no es una laxitud: son
/// ANCLAJES, el refinado no los toca nunca —`refine_step` recorre `1..len-1`—,
/// así que juzgar la banda por ellos es juzgar trabajo que no se ha hecho.
///
/// Y el ancla plegada, además, cae justo en el punto malo: se construye poniendo
/// las creases a **±π EXACTO**, que es donde las capas quedan coplanares y
/// superpuestas —lo que hace todo origami plano— y Möller lee como penetración
/// porque no modela grosor. Es el mismo motivo por el que [`RIGID_FOLD_ANGLE`]
/// se para en `0.99·π` en vez de llegar al plano.
///
/// Medido antes de existir esta regla, en el waterbomb 6×6: la única imagen
/// sucia de la banda era la **120 de 120**, el ancla. Como `repair_band` solo
/// recorre `1..len-1`, no podía tocarla jamás, y la comprobación sí la miraba:
/// `la_mejor` se quedaba vacía en TODAS las ventanas y la banda se rechazaba
/// entera. Quince segundos de segundo plano, garantizados, a cambio de nada, con
/// cualquier número de pasadas.
fn band_interior_self_intersects(mesh: &CollisionMesh, band: &[Vec<Point3<f64>>]) -> bool {
    let interior = band.len().saturating_sub(2);
    band.iter().skip(1).take(interior).any(|p| self_intersects(mesh, p))
}

/// Deformación máxima de una barra frente a su reposo, como fracción.
///
/// El papel se DOBLA, no se estira: cualquier valor apreciable dice que la forma
/// que se está mostrando no es isométrica con el papel plano — o sea, que no es
/// una forma que ese papel pueda adoptar de verdad.
pub fn max_bar_strain(positions: &[Point3<f64>], bars: &[Bar]) -> f64 {
    bars.iter()
        .filter(|b| b.rest_length > 0.0)
        .map(|b| ((positions[b.j] - positions[b.i]).norm() - b.rest_length).abs() / b.rest_length)
        .fold(0.0, f64::max)
}

/// Deformación por encima de la cual la figura NO tiene forma plegada y hay que
/// decírselo a quien la dibujó.
///
/// Dos por ciento, y el hueco que separa es enorme: cuando la simulación acierta
/// termina el recorrido entre 0.0 % y 0.2 %, y cuando no, entre 6.5 % y 13.7 %.
/// El umbral está a un factor 10 de unos y a un factor 3 de otros, así que no
/// hace falta afinarlo.
///
/// Ojo con lo que significa cruzarlo: que la forma en pantalla no es isométrica,
/// NO que el patrón sea imposible. Ver [`PhysicsSession::fold_distortion`].
pub const DISTORTION_WARNING: f64 = 0.02;

/// Tolerancia del gradiente del Newton de la banda ([`BandRelaxer::Newton`]),
/// relativa a `k_stretch·L` como `NewtonParams::grad_tol`.
///
/// Cada imagen se relaja de nuevo en cada una de las decenas o cientos de
/// pasadas de la NEB: resolverla a `1e-8` es sobre-resolver un punto fijo que se
/// vuelve a mover en la pasada siguiente. Medido (3×3, celda d4/k0.1, 2026-10-03,
/// `engine/tests/neb_perfil.rs`): de `1e-8` a `1e-3` el pico (16.757 % → 9.241 %),
/// el extremo (0.00 %), las penetraciones (0) y el desenlace NO cambian, y el
/// tiempo baja de 2.79 s a 1.43 s (iteraciones de Newton 19470 → 3723). Se fija
/// en `1e-6` —tres órdenes de magnitud por debajo de donde se mira (un
/// residuo de fuerza de 1e-6 veces la de una barra estirada su propia
/// longitud, ~1e-4 % de estirado)— por prudencia, no por haber hallado el
/// límite: 2.20 s (−21 %).
const BAND_GRAD_TOL: f64 = 1e-6;

/// Barridos de proyección por cada visita a una imagen de la banda, y pasadas
/// completas sobre la banda entera. Ver [`BandRefine`].
///
/// El producto es lo único que importa, y eso está MEDIDO: barriendo seis
/// repartos distintos —60×60, 20×180, 10×120, 5×240, 60×20, 20×60— la calidad
/// cae en dos grupos exactos según `barridos × pasadas`, sin que el reparto
/// cambie nada. No hay atajo: bajar el coste baja la calidad.
///
/// Se eligen 20×180 y no 60×60 —que dan lo mismo— porque reparten mejor: una
/// visita cuesta la tercera parte, así que el frame no se resiente aunque el
/// trabajo total tarde más en llegar.
const BAND_SWEEPS: usize = 20;
/// Ver [`BAND_SWEEPS`].
const BAND_PASSES: u32 = 300;

/// Cada cuántas pasadas se evalúa una candidata —reparada y comprobada— y se mira
/// si la banda sigue mejorando; cuánto tiene que haber bajado en la ventana para
/// que cuente; y cuántas ventanas flojas seguidas se aguantan antes de parar.
///
/// Son TRES cosas distintas y conviene no confundirlas, que es lo que hice
/// primero: la frecuencia de muestreo decide la CALIDAD (con ventanas de 40 el
/// waterbomb 2×2 terminaba en 2.24 % y con 20 en 2.07 %, porque la candidata se
/// coge más cerca de su mejor momento), mientras que la paciencia decide CUÁNDO
/// PARAR. Metiendo las dos en el mismo número, bajar la ventana para ganar
/// calidad recortaba al 3×3 de 7.87 % a 8.67 %.
///
/// La comprobación es por ventana y no pasada a pasada porque la mejora por
/// pasada ronda el 0.5 % — justo el orden del umbral—, así que un criterio
/// per-pasada dispara en falso sobre cualquier meseta. Medido con uno así: el
/// waterbomb 3×3 se paraba a las 46 pasadas con un 8.52 % de pico, mientras que
/// el 4×4, que es MÁS grande, llegaba a las 300 y terminaba en 2.69 %. Un
/// detector que castiga al mediano y deja pasar al grande no está detectando
/// nada.
///
/// Con la ventana, el criterio dice lo que se quería decir: «en cuarenta pasadas
/// no has bajado ni un 5 %, para».
const BAND_STALL_WINDOW: u32 = 20;
/// Ver [`BAND_STALL_WINDOW`].
const BAND_STALL_MARGIN: f64 = 0.95;
/// Ver [`BAND_STALL_WINDOW`].
const BAND_STALL_WINDOWS: u32 = 3;

/// Pasos de bisección al reparar una imagen que quedó atravesándose. Diez dan
/// una milésima del camino entre la original y la refinada, de sobra para no
/// tirar la ganancia por redondeo.
const BAND_REPAIR_STEPS: usize = 10;

/// Tolerancia de isometría para aceptar el estado plegado como ANCLAJE.
///
/// `reconstruct_positions` coloca las caras por rotaciones rígidas, así que un
/// estado que CIERRE sale isométrico exacto: medido, 0.000 % en los tres
/// waterbomb. Uno que no cierre sale roto —27.9 % en el fixture `non_rigid`—, y
/// el hueco entre ambos es tan grande que este umbral no es delicado.
const ANCHOR_TOLERANCE: f64 = 1e-6;

/// ¿Merece la pena cambiar el recorrido por esta banda ya reparada?
///
/// **Basta con que su pico no EMPEORE**, y la razón es que el pico no es lo
/// único que cambia: el último fotograma de la banda es el anclaje isométrico
/// exacto, así que adoptarla lleva el EXTREMO —que es lo que mide
/// [`PhysicsSession::fold_distortion`] y lo que el usuario mira— a 0.00 %.
///
/// Antes esto era un margen del 20 % sobre el pico de partida, y estaba mal por
/// tres motivos, los tres medidos:
///
/// 1. **Tiraba figuras que pasaban a CERRAR.** El waterbomb 5×5 bajaba el pico
///    del 12.95 % al 11.44 % —un 11.7 % relativo, insuficiente para el margen— y
///    se descartaba entero. Adoptándolo, su extremo va del 12.95 % al **0.00 %**
///    y la figura cierra a **180.0°**. Igual el 6×6: pico 11.81 % → 10.58 %,
///    extremo a 0.00 %, cierre a 180.0°.
/// 2. **El margen era relativo a un valor que varía.** «Mejora un 20 % de lo que
///    tenías» premia a los patrones que parten peor y castiga a los que parten
///    cerca de bien, que es justo al revés; y no guarda ninguna relación con
///    [`DISTORTION_WARNING`], que es el único umbral que el usuario ve.
/// 3. **El argumento del coste no se sostiene al juzgar.** El margen existía
///    «porque el refinado es caro»; cuando se decide, los segundos YA están
///    gastados y negarse no los devuelve.
///
/// Lo que sí sigue impidiendo —y es lo único que hacía falta— es cambiar el
/// recorrido por otro PEOR: reparar las imágenes sucias puede deshacer parte de
/// la ganancia, así que la banda se vuelve a pesar DESPUÉS de repararla y solo
/// entonces se juzga.
fn band_is_worth_adopting(baseline: f64, peor: f64) -> bool {
    peor <= baseline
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

/// Hasta dónde se conduce el plegado RÍGIDO con el mando al máximo.
///
/// No es π: en el plegado exactamente plano los paneles quedan coincidentes y la
/// continuación del solver rígido se mete en una configuración degenerada.
/// Medido sobre seis patrones, el solver alcanza EXACTAMENTE lo que se le pida
/// hasta `0.98·π` (176°) sin fallar ni uno.
///
/// Subido a `0.99·π` (178.2°) al perseguir el «no cierra del todo» del visor.
/// El margen que queda no es arbitrario: medido conduciendo los dos presets
/// hasta cada magnitud, el Bridge pasa la etapa de colisiones a 179.82° y falla
/// SOLO en 180.0° exacto —caras coplanares superpuestas, que es lo que hace
/// todo origami plano, leídas como penetración porque Möller no modela grosor—.
/// Acercarse más al plano compra poco y empieza a rozar ese punto.
///
/// El valor va emparejado con `planar::DEFAULT_TARGET_MAGNITUDE`, que es la
/// misma decisión tomada un piso más abajo: si los dos no coinciden, el mismo
/// dibujo cierra distinto según salga por el visor o por la validación.
const RIGID_FOLD_ANGLE: f64 = 0.99 * std::f64::consts::PI;

/// El recorrido de plegado según el solver RÍGIDO, si este patrón tiene uno.
///
/// # Por qué se pregunta esto ANTES de simular
///
/// Porque cuando existe, es mejor en todo. La física relaja hacia una forma
/// aproximada; el solver rígido devuelve la trayectoria EXACTA, isométrica por
/// construcción —reconstruye las posiciones aplicando rotaciones sobre el grafo
/// de caras, así que las longitudes de barra se conservan sin tener que
/// imponerlas—. Medido sobre los Miura del editor: **0.00 %** de deformación por
/// el camino rígido contra 6.5–13.7 % por el de física.
///
/// Y encima sale más barato: 3–108 ms el rígido contra 20–160 ms de precálculo
/// físico sobre los mismos patrones.
///
/// # Qué se le pide y qué no
///
/// Se le pide llegar a [`RIGID_FOLD_ANGLE`] con el SIGNO que el dibujo declara,
/// no a la magnitud que el CP lleva escrita: `planar` rellena
/// `target_fold_angle` con ±90° uniformes, que es un valor de relleno y no un
/// dato, y quedarse ahí dejaría el mando al máximo con el papel a medio doblar.
/// El signo sí es información —lo pone quien dibuja— y es lo que elige la rama.
///
/// # El límite, declarado
///
/// Esta trayectoria NO está protegida contra autointersección: la CCD gobierna
/// el camino de física, no este. `bar_hinge_solve` promete isometría y cierre de
/// lazos, no que el papel no se atraviese. Es el mismo contrato que ya tenía el
/// visor rígido, ahora también bajo el mando de plegado.
fn rigid_trajectory(cp: &CreasePattern) -> Option<FoldTrajectory> {
    let objetivo = rigid_targets(cp);
    let traj =
        crate::bar_hinge::bar_hinge_solve(&objetivo, &crate::bar_hinge::BarHingeConfig::default())
            .ok()?;
    // Los dos módulos miden el ángulo diedro CON EL MISMO CONVENIO, y por eso
    // aquí no se toca nada por decreto. Verificado sobre un fotograma intermedio
    // de una trayectoria real —estado válido, no degenerado, con residuo de
    // cierre 1.9e-15— comparando el `rho` del solver contra el diedro que mide
    // `physics`: **12 iguales, 0 opuestos** en un Miura 3×3 de libro.
    //
    // # La medida que decía lo contrario, y por qué estaba mal
    //
    // Antes esto reflejaba en Z siempre, y la justificación era una medida hecha
    // en el estado plegado a ±π. Ahí la comparación NO SIGNIFICA NADA: `+π` y
    // `−π` son la misma configuración física —es el corte de rama de `atan2`—,
    // así que el «signo» de un pliegue completamente cerrado es una moneda al
    // aire. De ahí salió tanto el falso «convenios opuestos» como el falso «la
    // relación no es uniforme, 9 opuestos y 3 iguales».
    //
    // Lo que sí era un fallo de verdad, y está arreglado, era el orden de los
    // flaps en `hinges_from_pattern`: iba por el devanado de las caras y caía a
    // un orden por índice sin significado. Ahora va por el lado geométrico.
    //
    // El reflejo se conserva pero se ELIGE midiendo ([`better_side_up`]), así
    // que con los convenios ya de acuerdo simplemente no se aplica. Se queda
    // como red por si un CP llega con las caras devanadas al revés.
    let mut frames: Vec<Vec<Point3<f64>>> = traj.frames.into_iter().map(|f| f.positions).collect();
    // Con menos de dos fotogramas no hay recorrido que recorrer.
    if frames.len() < 2 {
        return None;
    }
    // El reflejo se ELIGE midiendo, no por decreto: se cuenta cuántos pliegues
    // acaban en el sentido dibujado con el papel tal cual y del revés, y se
    // adopta el que más acierte. Ver [`better_side_up`].
    if better_side_up(cp, frames.last()?) {
        for f in frames.iter_mut() {
            for p in f.iter_mut() {
                p.z = -p.z;
            }
        }
    }
    // Y no se adopta sin MIRAR SI PLIEGA. Ver [`rigid_trajectory_folds_it`].
    if !rigid_trajectory_folds_it(cp, frames.last()?) {
        return None;
    }
    let samples = frames.len() - 1;
    Some(FoldTrajectory { frames, samples })
}

/// El patrón con los objetivos sobre los que pregunta [`rigid_trajectory`]:
/// ±[`RIGID_FOLD_ANGLE`] según la asignación, y el resto tal cual.
fn rigid_targets(cp: &CreasePattern) -> CreasePattern {
    use crate::cp::CreaseAssignment;
    let mut objetivo = cp.clone();
    for c in objetivo.creases.iter_mut() {
        c.target_fold_angle = match c.assignment {
            // Convenio de `planar`: montaña negativa, valle positivo.
            CreaseAssignment::Mountain => -RIGID_FOLD_ANGLE,
            CreaseAssignment::Valley => RIGID_FOLD_ANGLE,
            _ => c.target_fold_angle,
        };
    }
    objetivo
}

/// ¿Los objetivos del patrón son YA los de [`rigid_targets`]? Entonces el solver
/// que corrió sobre el patrón y el que correría [`rigid_trajectory`] son la
/// misma llamada, y su respuesta se puede reutilizar. Comparación EXACTA: una
/// pista se usa solo cuando no hay duda.
fn rigid_targets_match(cp: &CreasePattern) -> bool {
    rigid_targets(cp)
        .creases
        .iter()
        .zip(&cp.creases)
        .all(|(a, b)| a.target_fold_angle.to_bits() == b.target_fold_angle.to_bits())
}

/// ¿Se ve mejor el papel por el otro lado? Cuenta cuántos pliegues acaban en el
/// sentido dibujado con la geometría tal cual y reflejada en Z, y responde `true`
/// si reflejar acierta más.
///
/// # Por qué se elige en vez de imponerse
///
/// Porque antes se reflejaba SIEMPRE, y ese decreto salió de medir un solo
/// patrón —un vértice suelto, donde los cuatro pliegues salían opuestos— y
/// generalizarlo. Con patrones de varios vértices la relación no es uniforme: en
/// un Miura 3×3 de libro hay 3 creases que coinciden y 9 que no. Reflejar acierta
/// las nueve y estropea las tres.
///
/// Elegir por mayoría no arregla esas tres —el reflejo actúa sobre POSICIONES, y
/// las posiciones son un solo objeto rígido: no se puede reflejar media hoja—,
/// pero sí quita el decreto. Si algún patrón tiene la mayoría del otro lado, hoy
/// se le daría la vuelta sin motivo y con esto ya no.
///
/// El techo sigue siendo la fracción que coincide, y por eso la guarda de signos
/// de [`rigid_trajectory_folds_it`] sigue haciendo falta: mientras no cuadre el
/// convenio crease a crease en `hinges_from_pattern`, estos patrones se pliegan
/// por física.
fn better_side_up(cp: &CreasePattern, last: &[Point3<f64>]) -> bool {
    let Ok(hinges) = hinges_from_pattern(cp) else {
        return false;
    };
    let (mut tal_cual, mut reflejado) = (0usize, 0usize);
    for h in hinges.iter().filter(|h| h.kind == HingeKind::Fold) {
        let a = dihedral_angle(last, h.i, h.j, h.flap_a, h.flap_b);
        if a.abs() < 1e-9 {
            continue; // plano: su signo no dice nada
        }
        // Reflejar en Z cambia el signo de todos los diedros, así que el
        // recuento del otro lado es el complementario.
        if a.signum() == h.target_angle.signum() {
            tal_cual += 1;
        } else {
            reflejado += 1;
        }
    }
    reflejado > tal_cual
}

/// Fracción de los pliegues que tienen que doblarse de verdad para dar por buena
/// una trayectoria rígida, y respecto de qué se mide «de verdad».
///
/// Ocho de cada diez, contando como doblado el que llegue al 30 % del pliegue
/// más cerrado. El hueco que separa es enorme, así que los números no son
/// delicados — ver [`rigid_trajectory_folds_it`].
const RIGID_FOLDED_FRACTION: f64 = 0.8;
const RIGID_FOLDED_SHARE: f64 = 0.3;

/// ¿La trayectoria rígida pliega el patrón, o solo lo dobla por un par de sitios?
///
/// # Por qué hay que preguntarlo
///
/// Porque `bar_hinge_solve` puede devolver una trayectoria impecable —isométrica,
/// con los signos bien, un grado de libertad— que NO ES el plegado que el dibujo
/// describe. El estado plano es un punto de bifurcación con varias ramas, y la
/// del PLIEGUE SIMPLE —doblar por una línea y dejar el resto quieto— es un
/// movimiento rígido perfectamente legítimo del papel. Si la selección de modo
/// cae en esa rama, sale eso.
///
/// Y sale. Medido, contando cuántos pliegues llegan a doblarse de verdad:
///
/// | patrón            | rígido    | física   |
/// |-------------------|-----------|----------|
/// | vértice suelto    | 4/4       | 4/4      |
/// | Miura 3×3 fixture | 4/4       | 4/4      |
/// | Miura editor 2×2  | **2/4**   | 4/4      |
/// | Miura editor 3×3  | **3/12**  | 10/12    |
/// | Miura editor 4×4  | **4/24**  | 12/24    |
///
/// En cuanto hay más de un vértice interior, la rama elegida dobla el papel por
/// cuatro sitios y deja veinte pliegues sin tocar. Adoptar eso sería cambiar un
/// plegado aproximado por uno sencillamente equivocado.
///
/// # Lo que este filtro NO es
///
/// Un arreglo. Es una guarda: deja pasar lo que sirve y descarta lo que no, y el
/// día que la selección de rama encuentre el modo bueno —lo que el propio módulo
/// llama BUG-001— este filtro empezará a dejar pasar todo lo demás sin tocar
/// nada. Mientras tanto, el enrutado solo gana donde ya se ganaba.
fn rigid_trajectory_folds_it(cp: &CreasePattern, last: &[Point3<f64>]) -> bool {
    let Ok(hinges) = hinges_from_pattern(cp) else {
        return false;
    };
    let angulos: Vec<f64> = hinges
        .iter()
        .filter(|h| h.kind == HingeKind::Fold)
        .map(|h| dihedral_angle(last, h.i, h.j, h.flap_a, h.flap_b).abs())
        .collect();
    if angulos.is_empty() {
        return false;
    }
    let mayor = angulos.iter().cloned().fold(0.0_f64, f64::max);
    if mayor <= 0.0 {
        return false;
    }
    let doblados = angulos.iter().filter(|&&a| a >= RIGID_FOLDED_SHARE * mayor).count();
    if (doblados as f64) < RIGID_FOLDED_FRACTION * angulos.len() as f64 {
        return false;
    }
    // Y que doble EN EL SENTIDO DIBUJADO, que es lo único que el usuario
    // declara. Una trayectoria puede ser impecable —isométrica, participando
    // todo el papel— y plegar la mitad de las creases al revés: sería cambiar un
    // papel deformado por uno que contradice el dibujo, y eso no es un trato.
    //
    // Por debajo de un 3 % del pliegue más cerrado el signo es ruido: ese
    // pliegue está esencialmente plano y no dice nada.
    hinges.iter().filter(|h| h.kind == HingeKind::Fold).all(|h| {
        let a = dihedral_angle(last, h.i, h.j, h.flap_a, h.flap_b);
        a.abs() < 0.03 * mayor || a.signum() == h.target_angle.signum()
    })
}

/// Longitud CARACTERÍSTICA del papel: la barra media en reposo.
///
/// La media y no la mínima ni el diámetro: es la que dice a qué resolución está
/// mallado el papel, que es lo que gobierna el equilibrio entre doblar y
/// estirar. La mínima la secuestraría un solo triángulo fino, y el diámetro no
/// distinguiría un papel grande basto de uno grande muy subdividido.
fn characteristic_length(state: &PhysicsState) -> f64 {
    if state.bars.is_empty() {
        return CANONICAL_PAPER_LENGTH;
    }
    state.bars.iter().map(|b| b.rest_length).sum::<f64>() / state.bars.len() as f64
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

/// Pasos de relajación por cada avance del objetivo durante la ANIMACIÓN.
///
/// Ocho, y el número sale de una medición, no del gusto: sobre el Miura 3×3, la
/// energía cinética que el papel arrastra mientras se anima cae 14 veces al
/// pasar de 1 a 4 pasos por avance, y 73 veces con 16. Ocho está en la parte
/// plana de esa curva.
///
/// Con el visor dando ocho pasos de física por frame, esto deja el objetivo
/// avanzando UNA vez por frame — o sea, el ritmo de la animación es exactamente
/// el que `FOLD_RATE_PER_SECOND` promete, y los otros siete pasos son los que
/// dejan al papel llegar a la forma antes de pedirle la siguiente.
const RELAX_PER_ADVANCE: u32 = 8;

/// Cuántas formas se guardan del recorrido de plegado (ver [`FoldTrajectory`]).
///
/// Ciento veinte, y el número sale de dos cuentas. Por arriba: es el fotograma
/// lo que fija el grano del mando, y con 120 cada muesca del indicador mueve el
/// papel menos de un 1 % del recorrido — por debajo de lo que el ojo separa.
///
/// Por abajo: entre fotograma y fotograma se INTERPOLA, y la interpolación
/// lineal de un movimiento isométrico acorta las barras (la cuerda es más corta
/// que el arco). Medido comparando el estiramiento máximo justo sobre un
/// fotograma contra el del punto medio entre dos: **0.002 % en el vértice
/// suelto, 0.001 % en el Miura 3×3 y 0.086 % en el patrón no rígido**. Frente al
/// 1.2–4.5 % que ya trae la propia simulación (las barras son blandas), lo que
/// añade interpolar es ruido.
///
/// El coste es una sola vez, al entrar en 3D: 120 muestras × 8 pasos, medido en
/// 33–92 ms nativo sobre los patrones de prueba.
const TRAJECTORY_SAMPLES: usize = 120;

/// Fracción de la velocidad que sobrevive a cada subpaso en la sesión
/// interactiva (ver [`IntegratorParams::damping`]).
///
/// # Por qué 0.99 y no menos, que es lo MEDIDO
///
/// La intuición dice que un papel que no para de temblar necesita disipar más.
/// Es FALSA, y el barrido lo enseña sin lugar a dudas: contando los tramos en
/// los que el papel va en contra del mando durante un recorrido completo,
///
/// | damping | 1 vértice | Miura 3×3 | no rígido |
/// |---------|-----------|-----------|-----------|
/// | 1.00    | 7         | 0         | **18**    |
/// | **0.99**| **1**     | **1**     | **1**     |
/// | 0.50    | 7         | 6         | 14        |
/// | 0.00    | 6         | 4         | **23**    |
///
/// Con 0.00 —cuasi-estático puro, sin inercia ninguna— el patrón no rígido
/// retrocede en LOS VEINTE tramos de la ida. La razón es física: el papel plano
/// es un punto de bifurcación y el paisaje de energía está lleno de mínimos
/// locales; **la inercia es lo que le hace saltar la barrera**. Quitársela no lo
/// calma, lo deja atrapado en el primer hoyo.
///
/// 0.99 por subpaso son 0.82 por frame (veinte subpasos): lo justo para que el
/// temblor se apague sin quitarle al papel el impulso con el que se pliega.
const FOLD_DAMPING: f64 = 0.99;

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
    let shortest = state.bars.iter().map(|b| b.rest_length).fold(f64::INFINITY, f64::min);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cp::{Face, Vertex};
    use nalgebra::Point2;

    /// F0-1/F0-2: el criterio de «pliegue cerrado» a ±π, en UN solo sitio.
    /// ±π exactos con objetivo de cualquier signo caen del lado del objetivo;
    /// a 1e-12 de π también (ruido); a 1e-3 de π NO se enmascara (cierre
    /// físico al revés); sin signo o lejos de π es la identidad.
    #[test]
    fn dihedral_toward_gira_hacia_el_objetivo_solo_en_pi() {
        use std::f64::consts::PI;
        for theta in [PI, -PI] {
            assert_eq!(dihedral_toward(theta, 3.1), PI);
            assert_eq!(dihedral_toward(theta, -3.1), -PI);
        }
        assert_eq!(dihedral_toward(PI - 1e-12, -3.1), -(PI - 1e-12));
        assert_eq!(dihedral_toward(-(PI - 1e-12), 3.1), PI - 1e-12);
        // Cierre físico al revés a 1e-3 de π: NO se enmascara.
        assert_eq!(dihedral_toward(PI - 1e-3, -3.1), PI - 1e-3);
        assert_eq!(dihedral_toward(-(PI - 1e-3), 3.1), -(PI - 1e-3));
        // Sin objetivo o lejos de π: identidad.
        assert_eq!(dihedral_toward(PI, 0.0), PI);
        assert_eq!(dihedral_toward(1.0, -3.1), 1.0);
        assert_eq!(dihedral_toward(-2.0, 3.1), -2.0);
    }

    /// Dos triángulos INDEPENDIENTES (dos papeles sueltos): la geometría mínima
    /// donde «se atraviesa» tiene sentido, porque no comparten ningún vértice y
    /// por tanto no los salta la exclusión de adyacentes de
    /// [`self_intersects`].
    fn dos_triangulos() -> CreasePattern {
        let vtx = || Vertex { position: Point2::new(0.0, 0.0), is_boundary: true };
        CreasePattern {
            vertices: (0..6).map(|_| vtx()).collect(),
            creases: vec![],
            faces: vec![Face { vertices: vec![0, 1, 2] }, Face { vertices: vec![3, 4, 5] }],
        }
    }

    /// El segundo triángulo ATRAVIESA al primero: sus vértices caen a ambos
    /// lados del plano `z = 0` y su cruce cae dentro del primero.
    fn imagen_sucia() -> Vec<Point3<f64>> {
        vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(2.0, 0.0, 0.0),
            Point3::new(0.0, 2.0, 0.0),
            Point3::new(0.2, 0.2, -0.5),
            Point3::new(1.2, 0.2, 0.5),
            Point3::new(0.2, 1.2, 0.5),
        ]
    }

    /// El segundo triángulo, entero por encima: no toca al primero.
    fn imagen_limpia() -> Vec<Point3<f64>> {
        vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(2.0, 0.0, 0.0),
            Point3::new(0.0, 2.0, 0.0),
            Point3::new(0.2, 0.2, 1.0),
            Point3::new(1.2, 0.2, 1.0),
            Point3::new(0.2, 1.2, 1.0),
        ]
    }

    /// GARANTIZA que el veredicto de la banda NO depende de los ANCLAJES.
    ///
    /// El refinado mueve las imágenes `1..len-1` y deja los dos extremos
    /// exactamente como estaban, así que juzgarlos es juzgar trabajo que no se
    /// ha hecho. El ancla plegada, además, se construye a ±π EXACTO, que es el
    /// ángulo donde las capas quedan coplanares y superpuestas —lo que hace todo
    /// origami plano— y Möller lee como penetración por no modelar grosor; es el
    /// mismo motivo por el que [`RIGID_FOLD_ANGLE`] se para en `0.99·π`.
    ///
    /// Medido antes de existir esta regla: en el waterbomb 6×6 la única imagen
    /// sucia era la **120 de 120** —el ancla—, y como `repair_band` solo recorre
    /// `1..len-1` no podía tocarla nunca. La banda se rechazaba entera en cada
    /// ventana, con `la_mejor` vacía, quemando 15 s garantizados a cambio de
    /// nada, con cualquier número de pasadas.
    #[test]
    fn el_veredicto_de_la_banda_ignora_los_anclajes() {
        let mesh = collision_mesh(&dos_triangulos());
        let banda = vec![imagen_sucia(), imagen_limpia(), imagen_limpia(), imagen_sucia()];
        // Que el test MUERDA: los dos extremos se atraviesan de verdad. Sin
        // esto, pasaría igual con una banda entera limpia y no probaría nada.
        assert!(
            self_intersects(&mesh, &banda[0]),
            "el primer anclaje debe atravesarse para que el test signifique algo"
        );
        assert!(
            self_intersects(&mesh, &banda[3]),
            "el último anclaje debe atravesarse para que el test signifique algo"
        );
        assert!(
            !band_interior_self_intersects(&mesh, &banda),
            "una banda cuyo interior está limpio NO puede rechazarse por sus anclajes"
        );
    }

    /// GARANTIZA lo contrario: la exclusión es SOLO de los extremos. Una imagen
    /// sucia entre medias —que sí es trabajo del refinado— se sigue cazando.
    #[test]
    fn una_imagen_interior_sucia_sigue_rechazando_la_banda() {
        let mesh = collision_mesh(&dos_triangulos());
        let banda = vec![imagen_limpia(), imagen_sucia(), imagen_limpia()];
        assert!(
            band_interior_self_intersects(&mesh, &banda),
            "la imagen 1 la mueve el refinado: si se atraviesa, la banda no vale"
        );
    }

    /// GARANTIZA que una mejora PEQUEÑA del pico se adopta igual, porque el
    /// pico no es lo único que cambia.
    ///
    /// El caso que lo motiva, medido: el waterbomb 5×5 baja el pico del 12.95 %
    /// al 11.44 % —un 11.7 % relativo— y el margen del 20 % que había antes lo
    /// rechazaba. Pero el ÚLTIMO fotograma de la banda es el anclaje isométrico
    /// exacto, así que adoptarla lleva el EXTREMO del 12.95 % al **0.00 %** y la
    /// figura pasa a cerrar a 180.0°. Rechazar eso por el pico intermedio es
    /// juzgar el recorrido entero por su peor momento y tirar lo que el usuario
    /// mira, que es la figura terminada.
    #[test]
    fn una_mejora_pequena_del_pico_se_adopta_igual() {
        assert!(
            band_is_worth_adopting(0.129_545, 0.114_425),
            "el 5×5 mejora de verdad y su extremo se vuelve isométrico: entra"
        );
        assert!(band_is_worth_adopting(0.118_130, 0.105_821), "y el 6×6 igual");
    }

    /// GARANTIZA lo único que la puerta tiene que seguir impidiendo: cambiar el
    /// recorrido por otro PEOR. La reparación de las imágenes sucias puede
    /// deshacer parte de la ganancia, así que se vuelve a pesar despues.
    #[test]
    fn una_banda_peor_no_entra() {
        assert!(!band_is_worth_adopting(0.1295, 0.1300));
        assert!(
            band_is_worth_adopting(0.1295, 0.1295),
            "empatar en el pico NO es empatar: el extremo se vuelve isométrico igual"
        );
    }

    /// El segundo triángulo, muy por encima: otra imagen limpia, pero DISTINTA
    /// de [`imagen_limpia`], para poder distinguir hacia cuál se retrocedió.
    fn imagen_limpia_lejos() -> Vec<Point3<f64>> {
        vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(2.0, 0.0, 0.0),
            Point3::new(0.0, 2.0, 0.0),
            Point3::new(0.2, 0.2, 4.0),
            Point3::new(1.2, 0.2, 4.0),
            Point3::new(0.2, 1.2, 4.0),
        ]
    }

    /// El vértice `v` de la imagen `m`, escrito como mezcla `r + (d − r)·t`:
    /// devuelve `t` si TODOS los vértices comparten el mismo, y `None` si no.
    /// Es la forma de comprobar HACIA QUÉ se retrocedió, no solo que se limpió.
    fn mezcla_entre(
        m: &[Point3<f64>],
        r: &[Point3<f64>],
        d: &[Point3<f64>],
        v: usize,
    ) -> Option<f64> {
        let t = (m[v].z - r[v].z) / (d[v].z - r[v].z);
        for k in 0..r.len() {
            if (m[k] - (r[k] + (d[k] - r[k]) * t)).norm() > 1e-12 {
                return None;
            }
        }
        Some(t)
    }

    /// GARANTIZA que la reparación retrocede hacia el VECINO LIMPIO de la banda,
    /// no hacia una referencia lejana.
    ///
    /// Es la corrección de la meseta del waterbomb 3×3. Antes se retrocedía
    /// siempre al fotograma ORIGINAL —el más lejano y el más deformado—, y eso
    /// convertía un fallo LOCAL de una imagen en una regresión GLOBAL: medido a
    /// las 300 pasadas, la banda iba por 6.65 % y la candidata reparada salía en
    /// 12.19 %. Cuanto mejor se ponía la banda, más daño hacía la reparación.
    #[test]
    fn la_reparacion_retrocede_hacia_el_vecino_limpio_de_la_banda() {
        let mesh = collision_mesh(&dos_triangulos());
        let sucia = imagen_sucia();
        // Los dos vecinos son limpios pero DISTINTOS, para que se vea a cuál va.
        let mut banda = vec![
            imagen_sucia(),        // ancla: no se toca ni se usa
            imagen_limpia(),       // vecino i−1
            sucia.clone(),         // la sucia
            imagen_limpia_lejos(), // vecino i+1
            imagen_sucia(),        // ancla
        ];
        // La referencia lejana existe, y NO debe usarse habiendo vecino.
        let referencia = vec![imagen_limpia_lejos(); 5];
        repair_band(&mesh, &mut banda, &referencia);

        assert!(
            !self_intersects(&mesh, &banda[2]),
            "una imagen reparada no puede seguir atravesándose"
        );
        let t = mezcla_entre(&banda[2], &imagen_limpia(), &sucia, 3)
            .expect("el resultado debe ser una mezcla exacta vecino→sucia");
        assert!(
            (0.0..1.0).contains(&t),
            "el retroceso va del vecino (0) a la sucia (1); salió t = {t}"
        );
    }

    /// GARANTIZA que los ANCLAJES no se usan como destino del retroceso, aunque
    /// estén al lado. El de la punta es el papel plegado del todo y el de la
    /// cabeza es el papel PLANO: retroceder ahí sería tirar el recorrido entero
    /// por una imagen.
    #[test]
    fn el_retroceso_nunca_usa_un_anclaje() {
        let mesh = collision_mesh(&dos_triangulos());
        let sucia = imagen_sucia();
        // Único interior limpio: el 1. Los anclajes 0 y 3 son `imagen_limpia`,
        // y si se usaran, el resultado sería una mezcla hacia ELLOS.
        let mut banda =
            vec![imagen_limpia(), imagen_limpia_lejos(), sucia.clone(), imagen_limpia()];
        let referencia = vec![imagen_limpia(); 4];
        repair_band(&mesh, &mut banda, &referencia);
        let t = mezcla_entre(&banda[2], &imagen_limpia_lejos(), &sucia, 3);
        assert!(t.is_some(), "debió retroceder hacia el interior limpio (1), no hacia un anclaje");
    }

    /// GARANTIZA el último recurso: sin ningún vecino interior limpio se usa la
    /// referencia que da el llamante. Con una sola imagen interior no hay vecino
    /// posible.
    #[test]
    fn sin_vecino_limpio_se_usa_la_referencia_del_llamante() {
        let mesh = collision_mesh(&dos_triangulos());
        let sucia = imagen_sucia();
        let mut banda = vec![imagen_limpia(), sucia.clone(), imagen_limpia()];
        let referencia = vec![imagen_limpia(), imagen_limpia_lejos(), imagen_limpia()];
        repair_band(&mesh, &mut banda, &referencia);
        assert!(!self_intersects(&mesh, &banda[1]));
        assert!(
            mezcla_entre(&banda[1], &imagen_limpia_lejos(), &sucia, 3).is_some(),
            "sin vecino, el destino es la referencia del llamante"
        );
    }

    /// GARANTIZA que una banda sin interior no da un veredicto inventado: con
    /// dos imágenes o menos, todo lo que hay son anclajes.
    #[test]
    fn una_banda_sin_interior_no_tiene_nada_que_juzgar() {
        let mesh = collision_mesh(&dos_triangulos());
        assert!(!band_interior_self_intersects(&mesh, &[]));
        assert!(!band_interior_self_intersects(&mesh, &[imagen_sucia()]));
        assert!(!band_interior_self_intersects(&mesh, &[imagen_sucia(), imagen_sucia()]));
    }

    /// 3.3: el relajador Newton de la banda toma una imagen sucia (un fotograma
    /// del recorrido XPBD, que estira varios %) y la relaja SIN NaN y bajando el
    /// estirado; y `Xpbd` (el default) no devuelve informe de Newton.
    #[test]
    fn el_relajador_newton_de_la_banda_baja_el_estirado_sin_nan() {
        let cp = CreasePattern::from_json_str(include_str!("../tests/fixtures/waterbomb_3x3.json"))
            .unwrap();
        let mut s = PhysicsSession::folded_from_pattern(
            &cp,
            &PhysicsParams::default(),
            Material::default(),
        )
        .unwrap();
        s.precompute_trajectory(120);
        let imagen = s.trajectory.as_ref().unwrap().frame_data()[100].clone();
        let bending: Vec<Hinge> =
            s.hinges.iter().filter(|h| h.kind == HingeKind::Bending).cloned().collect();
        let antes = max_bar_strain(&imagen, &s.state.bars);
        assert!(antes > 0.01, "la imagen de partida debe estar sucia: {antes}");

        let mut ws = Default::default();
        let (x, inf) = s.relax_band_image(&imagen, &bending, &mut ws, None);
        assert!(inf.is_none(), "con Xpbd no hay informe de Newton");
        assert_eq!(x.len(), imagen.len());

        s.band_relaxer = BandRelaxer::Newton(crate::newton_fold::BarrierParams {
            dhat_over_gap: 4.0,
            kappa_over_kstretch: 1.0,
        });
        let mut ws = Default::default();
        let (x, inf) = s.relax_band_image(&imagen, &bending, &mut ws, None);
        let inf = inf.expect("con Newton hay informe");
        assert!(x.iter().all(|p| p.coords.iter().all(|c| c.is_finite())), "NaN en la imagen");
        let despues = max_bar_strain(&x, &s.state.bars);
        assert!(despues < antes, "el estirado debia bajar: {antes} -> {despues}");
        assert!(inf.iters >= 1, "debio iterar: {inf:?}");
    }

    /// La tolerancia de banda (`BAND_GRAD_TOL`) no empeora la imagen frente a la
    /// del solver (`1e-8`): el estirado resultante difiere menos de 1e-4 (0.01 %)
    /// y no necesita más iteraciones.
    #[test]
    fn la_tolerancia_de_banda_no_empeora_la_imagen() {
        let cp = CreasePattern::from_json_str(include_str!("../tests/fixtures/waterbomb_3x3.json"))
            .unwrap();
        let mut s = PhysicsSession::folded_from_pattern(
            &cp,
            &PhysicsParams::default(),
            Material::default(),
        )
        .unwrap();
        s.precompute_trajectory(120);
        let imagen = s.trajectory.as_ref().unwrap().frame_data()[100].clone();
        let bending: Vec<Hinge> =
            s.hinges.iter().filter(|h| h.kind == HingeKind::Bending).cloned().collect();
        let barrera =
            crate::newton_fold::BarrierParams { dhat_over_gap: 4.0, kappa_over_kstretch: 1.0 };
        s.band_relaxer = BandRelaxer::Newton(barrera);
        let (x_banda, inf_banda) =
            s.relax_band_image(&imagen, &bending, &mut Default::default(), None);
        let inf_banda = inf_banda.unwrap();

        // La misma imagen con la tolerancia estricta del solver.
        let mut est = PhysicsState {
            positions: imagen.clone(),
            velocities: vec![Vector3::zeros(); s.state.masses.len()],
            masses: s.state.masses.clone(),
            bars: s.state.bars.clone(),
        };
        let estricta = crate::newton_fold::NewtonParams {
            inertia_carry: 0.0,
            barrier: Some(barrera),
            band_image: true,
            ..s.newton_params
        };
        assert!(estricta.grad_tol < BAND_GRAD_TOL);
        let inf_estricta = crate::newton_fold::solve_sample(
            &mut est,
            &bending,
            &s.material,
            &s.mesh,
            &s.ccd,
            s.safety,
            &s.pinned,
            0.0,
            &estricta,
            &crate::newton_fold::targets::FoldTargets::Uniform,
            &mut Default::default(),
        );
        let (a, b) = (
            max_bar_strain(&x_banda, &s.state.bars),
            max_bar_strain(&est.positions, &s.state.bars),
        );
        assert!((a - b).abs() < 1e-4, "estirado de banda {a} vs estricto {b}");
        assert!(inf_banda.iters <= inf_estricta.iters, "{inf_banda:?} vs {inf_estricta:?}");
    }
}
