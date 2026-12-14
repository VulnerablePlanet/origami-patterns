//! Detección de colisión CONTINUA (CCD) — Fase 8.5 (ADR-0007).
//!
//! Evita penetraciones a lo largo de TODO el intervalo de movimiento, no solo
//! en los extremos. Narrow-phase por **avance conservativo aditivo** (ACCD, Li
//! et al., "Codimensional IPC", SIGGRAPH 2021): en vez de resolver la cúbica de
//! coplanaridad (frágil en casos rasantes/coplanares/raíz doble — justo el
//! benchmark adversarial de Wang et al. 2021), se avanza el tiempo por pasos que
//! NUNCA cierran del todo la distancia mínima entre las dos primitivas.
//!
//! GARANTÍA (el contrato): el tiempo de impacto devuelto es una COTA INFERIOR
//! del real, así que la CCD NUNCA tiene falsos negativos (jamás se pierde una
//! colisión); a cambio puede tener falsos positivos (avisar de una colisión que
//! rozaba). Y si se agota el presupuesto de iteraciones se devuelve
//! [`CcdResult::Indeterminate`], JAMÁS [`CcdResult::Safe`] — colgarse o mentir
//! "seguro" no es una opción (doctrina del engine, como `CcdIndeterminate` vs
//! `Safe` del plan y `DegreeTooLarge` de `flat_fold`).

use crate::cp::{CreasePattern, VertexId};
use nalgebra::Point3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Resultado de una consulta CCD sobre un par de primitivas en `[0, 1]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CcdResult {
    /// No hay colisión en el intervalo: la distancia se mantuvo positiva.
    Safe,
    /// Colisión en `toi ∈ [0, 1)` — cota INFERIOR del tiempo de impacto real.
    Collision { toi: f64 },
    /// Se agotó el presupuesto de iteraciones antes de concluir. NUNCA es
    /// seguro: el llamador debe frenar el paso o refinar.
    Indeterminate,
}

/// Parámetros del avance conservativo.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CcdParams {
    /// Separación ABSOLUTA por debajo de la cual dos capas cuentan como en
    /// contacto. Es una LONGITUD (del orden del grosor del papel), no un ratio.
    ///
    /// # El fallo que este campo corrige, y por qué era invisible
    ///
    /// Antes esto era `gap_ratio` y el umbral se calculaba `gap_ratio · d0`: una
    /// fracción de la distancia INICIAL de cada paso. Suena a criterio de
    /// convergencia razonable —lo es— y es inservible como umbral de contacto,
    /// porque **se desvanece exactamente cuando hace falta**: el avance
    /// conservativo cierra una fracción fija de la distancia por iteración, así
    /// que la separación decae geométricamente hacia cero y el umbral decae CON
    /// ella. Nunca se declara contacto; se declara una asíntota.
    ///
    /// Medido sobre el recorrido de plegado del fixture `non_rigid`, en el
    /// instante en que el papel se atravesaba:
    ///
    /// | magnitud                          | valor    |
    /// |-----------------------------------|----------|
    /// | separación arista–arista de entrada | 9.03e-14 |
    /// | barra más corta del papel          | 0.922    |
    /// | umbral que salía de `1e-3 · d0`    | 9.03e-17 |
    /// | separación al salir                | 5.05e-4 **al otro lado** |
    ///
    /// Un umbral de 9e-17 está por debajo de la resolución del `f64` a esa
    /// escala: la CCD miraba dos aristas pegadas a precisión de máquina, decía
    /// «hay sitio de sobra» y las dejaba cruzarse. Un FALSO NEGATIVO — lo único
    /// que ADR-0007 §4 promete no cometer jamás.
    ///
    /// El grosor del papel es una longitud absoluta, y el umbral tiene que serlo
    /// también. `d0` conserva su papel legítimo: gobernar el tamaño del paso del
    /// bucle de avance, no decidir qué es tocarse.
    ///
    /// El valor por defecto está a la escala CANÓNICA (papel de longitud 1);
    /// quien simule un papel de otro tamaño lo traduce — ver
    /// [`physics::contact_thickness_for`](crate::physics::contact_thickness_for),
    /// que es el mismo criterio que ya aplica `Material::for_paper_of_size`.
    pub contact_gap: f64,
    /// Tope de iteraciones de avance. Al superarlo → `Indeterminate`.
    pub max_iterations: usize,
}

impl Default for CcdParams {
    fn default() -> Self {
        Self { contact_gap: 1e-3, max_iterations: 1000 }
    }
}

const SEG_EPS: f64 = 1e-12;

fn lerp(s: &Point3<f64>, e: &Point3<f64>, t: f64) -> Point3<f64> {
    s + (e - s) * t
}

/// CCD punto–cara (vertex–face): tiempo de impacto entre un punto y un triángulo
/// que se mueven linealmente de su posición `_0` a `_1` en `[0, 1]`.
#[allow(clippy::too_many_arguments)]
pub fn vertex_face_toi(
    p0: &Point3<f64>,
    p1: &Point3<f64>,
    a0: &Point3<f64>,
    a1: &Point3<f64>,
    b0: &Point3<f64>,
    b1: &Point3<f64>,
    c0: &Point3<f64>,
    c1: &Point3<f64>,
    params: &CcdParams,
) -> CcdResult {
    let mean = ((p1 - p0) + (a1 - a0) + (b1 - b0) + (c1 - c0)) / 4.0;
    // Cota de la velocidad de acercamiento entre el punto y CUALQUIER punto del
    // triángulo (velocidades relativas al baricentro del movimiento).
    let l = (p1 - p0 - mean).norm()
        + (a1 - a0 - mean).norm().max((b1 - b0 - mean).norm()).max((c1 - c0 - mean).norm());
    advance(l, params, |t| {
        point_triangle_distance(
            &lerp(p0, p1, t),
            &lerp(a0, a1, t),
            &lerp(b0, b1, t),
            &lerp(c0, c1, t),
        )
    })
}

/// CCD arista–arista (edge–edge): tiempo de impacto entre dos segmentos que se
/// mueven linealmente en `[0, 1]`.
#[allow(clippy::too_many_arguments)]
pub fn edge_edge_toi(
    p0: &Point3<f64>,
    p1: &Point3<f64>,
    q0: &Point3<f64>,
    q1: &Point3<f64>,
    r0: &Point3<f64>,
    r1: &Point3<f64>,
    s0: &Point3<f64>,
    s1: &Point3<f64>,
    params: &CcdParams,
) -> CcdResult {
    let mean = ((p1 - p0) + (q1 - q0) + (r1 - r0) + (s1 - s0)) / 4.0;
    let l = (p1 - p0 - mean).norm().max((q1 - q0 - mean).norm())
        + (r1 - r0 - mean).norm().max((s1 - s0 - mean).norm());
    advance(l, params, |t| {
        segment_segment_distance(
            &lerp(p0, p1, t),
            &lerp(q0, q1, t),
            &lerp(r0, r1, t),
            &lerp(s0, s1, t),
        )
    })
}

/// Fracción de la distancia-a-contacto que se cubre en cada paso de avance. Al
/// ser < 1 el paso NUNCA cierra del todo la distancia (queda margen ≥ `s·d`),
/// así que la distancia se mantiene positiva en todo el tramo recorrido —sin
/// falsos negativos— y a la vez decrece geométricamente (converge en pasos
/// logarítmicos, sin el Zenón del avance puramente aditivo).
const STEP_FRACTION: f64 = 0.8;

/// Fracción de la separación que se conserva cuando las primitivas ya arrancan
/// DENTRO del margen de contacto.
///
/// En ese caso no se puede prometer `contact_gap` —ya está incumplido—, y poner
/// el umbral ahí devolvería `toi = 0` a todo paso, congelando también el
/// movimiento que SEPARA las capas (que es precisamente el que hay que dejar
/// pasar: ADR-0007, nota de 8.9). Se baja entonces el listón a la mitad de la
/// separación que hay: separarse pasa libre, acercarse puede cerrar como mucho
/// la mitad de lo que queda, y el cero es inalcanzable en cualquier número de
/// pasos.
///
/// No es el `gap_ratio` de antes con otro nombre: aquel valía `1e-3` y se
/// aplicaba SIEMPRE, así que el papel iba resbalando hacia el cero paso a paso.
/// Este solo entra cuando algo ya metió las capas dentro del grosor, y con un
/// factor que hace la deriva lenta y visible en vez de instantánea.
const TOUCHING_FRACTION: f64 = 0.5;

/// Bucle de avance conservativo compartido por VF y EE. `l` es la cota superior
/// de la velocidad de cierre; `distance_at(t)` la distancia entre las primitivas
/// en el instante `t`. Cada paso avanza `STEP_FRACTION·d/l`: como el cierre real
/// no supera `l`, la distancia baja como mucho a `(1−STEP_FRACTION)·d > 0` en el
/// tramo, y decrece geométricamente hasta el umbral de contacto.
///
/// El umbral es ABSOLUTO ([`CcdParams::contact_gap`]) y por eso el bucle
/// TERMINA rápido: la distancia decae como `(1−STEP_FRACTION)^n` y el umbral no
/// se mueve, así que basta `log(gap/d0) / log(1−STEP_FRACTION)` iteraciones
/// —seis para bajar de 1 a 1e-4—. El Zenón que documenta ADR-0007 §8.5 venía del
/// paso ADITIVO `(d−gap)/l`, no del umbral; el paso geométrico se conserva
/// intacto y sigue siendo lo que lo evita.
fn advance(l: f64, params: &CcdParams, distance_at: impl Fn(f64) -> f64) -> CcdResult {
    if l == 0.0 {
        return CcdResult::Safe; // sin movimiento relativo, sin acercamiento.
    }
    let d0 = distance_at(0.0);
    // Normalmente manda el grosor; solo si ya se está dentro de él manda la
    // separación que queda. Ver [`TOUCHING_FRACTION`].
    let contact = params.contact_gap.min(d0 * TOUCHING_FRACTION);
    if d0 <= contact {
        return CcdResult::Collision { toi: 0.0 }; // ya en contacto al arrancar.
    }
    let mut t = 0.0;
    for _ in 0..params.max_iterations {
        let d = distance_at(t);
        if d <= contact {
            return CcdResult::Collision { toi: t };
        }
        let next = t + STEP_FRACTION * d / l;
        if next >= 1.0 {
            // El avance conservativo certifica el TRAMO, no el EXTREMO: la cota
            // dice que la distancia no baja de `(1−STEP_FRACTION)·d` dentro del
            // último salto, y eso puede seguir siendo más de `contact` mientras
            // el destino queda por debajo. Con el umbral relativo de antes esto
            // no se notaba —el umbral era tan pequeño que nunca lo cruzaba
            // nadie—; con el umbral absoluto es un caso real: el paso entero
            // deja las dos capas más juntas que el grosor del papel.
            //
            // Se frena entonces en el último instante certificado, que es `t`.
            if distance_at(1.0) <= contact {
                return CcdResult::Collision { toi: t };
            }
            return CcdResult::Safe;
        }
        t = next;
    }
    CcdResult::Indeterminate
}

// ---------------------------------------------------------------------------
// Distancias geométricas (Ericson, "Real-Time Collision Detection")
// ---------------------------------------------------------------------------

/// Distancia de un punto al triángulo `abc` (0 si cae dentro/sobre él).
fn point_triangle_distance(
    p: &Point3<f64>,
    a: &Point3<f64>,
    b: &Point3<f64>,
    c: &Point3<f64>,
) -> f64 {
    (p - closest_point_on_triangle(p, a, b, c)).norm()
}

fn closest_point_on_triangle(
    p: &Point3<f64>,
    a: &Point3<f64>,
    b: &Point3<f64>,
    c: &Point3<f64>,
) -> Point3<f64> {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(&ap);
    let d2 = ac.dot(&ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return *a;
    }
    let bp = p - b;
    let d3 = ab.dot(&bp);
    let d4 = ac.dot(&bp);
    if d3 >= 0.0 && d4 <= d3 {
        return *b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return a + ab * v;
    }
    let cp = p - c;
    let d5 = ab.dot(&cp);
    let d6 = ac.dot(&cp);
    if d6 >= 0.0 && d5 <= d6 {
        return *c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return a + ac * w;
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return b + (c - b) * w;
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    a + ab * v + ac * w
}

/// Distancia mínima entre los segmentos `p→q` y `r→s`.
fn segment_segment_distance(
    p: &Point3<f64>,
    q: &Point3<f64>,
    r: &Point3<f64>,
    s: &Point3<f64>,
) -> f64 {
    let (sc, tc) = segment_segment_params(p, q, r, s);
    let c1 = p + (q - p) * sc;
    let c2 = r + (s - r) * tc;
    (c1 - c2).norm()
}

/// Parámetros de los puntos más cercanos de `p→q` y `r→s` (Ericson). Segmentos
/// degenerados a punto se tratan con el parámetro fijado a 0.
fn segment_segment_params(
    p: &Point3<f64>,
    q: &Point3<f64>,
    r: &Point3<f64>,
    s: &Point3<f64>,
) -> (f64, f64) {
    let d1 = q - p; // dirección del segmento 1
    let d2 = s - r; // dirección del segmento 2
    let rr = p - r;
    let a = d1.dot(&d1);
    let e = d2.dot(&d2);
    let f = d2.dot(&rr);

    let (sc, tc);
    if a <= SEG_EPS && e <= SEG_EPS {
        return (0.0, 0.0); // ambos son puntos
    }
    if a <= SEG_EPS {
        sc = 0.0;
        tc = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(&rr);
        if e <= SEG_EPS {
            tc = 0.0;
            sc = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(&d2);
            let denom = a * e - b * b;
            let s_param =
                if denom != 0.0 { ((b * f - c * e) / denom).clamp(0.0, 1.0) } else { 0.0 };
            let t_param = (b * s_param + f) / e;
            if t_param < 0.0 {
                tc = 0.0;
                sc = (-c / a).clamp(0.0, 1.0);
            } else if t_param > 1.0 {
                tc = 1.0;
                sc = ((b - c) / a).clamp(0.0, 1.0);
            } else {
                tc = t_param;
                sc = s_param;
            }
        }
    }
    (sc, tc)
}

/// Distancia mínima entre dos segmentos, pública para que el broad-phase y los
/// tests midan separaciones estáticas.
pub fn segment_segment_gap(
    p: &Point3<f64>,
    q: &Point3<f64>,
    r: &Point3<f64>,
    s: &Point3<f64>,
) -> f64 {
    segment_segment_distance(p, q, r, s)
}

/// Distancia mínima punto–triángulo, pública para chequeos estáticos.
pub fn point_triangle_gap(
    p: &Point3<f64>,
    a: &Point3<f64>,
    b: &Point3<f64>,
    c: &Point3<f64>,
) -> f64 {
    point_triangle_distance(p, a, b, c)
}

/// Coordenadas baricéntricas del punto de `abc` más cercano a `p`.
///
/// Las mismas ramas que [`closest_point_on_triangle`] —de ahí que estén juntas—,
/// pero devolviendo los PESOS en vez del punto. Los pesos son lo que necesita el
/// constraint de contacto para repartir la corrección entre los tres vértices de
/// la cara conservando el momento (`Σ∇C = 0`); reconstruirlos a posteriori desde
/// el punto es un sistema mal condicionado cuando el triángulo es fino.
pub fn closest_barycentric(
    p: &Point3<f64>,
    a: &Point3<f64>,
    b: &Point3<f64>,
    c: &Point3<f64>,
) -> [f64; 3] {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(&ap);
    let d2 = ac.dot(&ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = p - b;
    let d3 = ab.dot(&bp);
    let d4 = ac.dot(&bp);
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return [1.0 - v, v, 0.0];
    }
    let cp = p - c;
    let d5 = ab.dot(&cp);
    let d6 = ac.dot(&cp);
    if d6 >= 0.0 && d5 <= d6 {
        return [0.0, 0.0, 1.0];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return [1.0 - w, 0.0, w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return [0.0, 1.0 - w, w];
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    [1.0 - v - w, v, w]
}

/// Parámetros `(s, t) ∈ [0,1]²` de los puntos más cercanos entre `p→q` y `r→s`.
/// Los pesos que el constraint de contacto arista–arista reparte entre los
/// cuatro extremos; ver [`closest_barycentric`] para el mismo motivo.
pub fn closest_segment_params(
    p: &Point3<f64>,
    q: &Point3<f64>,
    r: &Point3<f64>,
    s: &Point3<f64>,
) -> (f64, f64) {
    segment_segment_params(p, q, r, s)
}

// ===========================================================================
// 8.5 parte 2 — Broad-phase (AABB barrido) y pipeline de malla
// ===========================================================================

/// Malla de colisión derivada del CP: triángulos (caras en abanico) y aristas
/// únicas. La entrada del pipeline CCD sobre todo el papel.
///
/// Lleva además la FORMA de los dos BVH del broad-phase, decidida aquí y usada
/// en todos los pasos. Ver [`BvhTopology`] para por qué eso no se recalcula.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollisionMesh {
    pub triangles: Vec<[VertexId; 3]>,
    pub edges: Vec<[VertexId; 2]>,
    tri_bvh: BvhTopology,
    edge_bvh: BvhTopology,
}

/// Construye la malla de colisión triangulando cada cara en abanico y
/// recolectando las aristas únicas de los triángulos. Determinista.
///
/// Y decide de paso la forma de los BVH, usando la disposición PLANA del patrón:
/// agrupar primitivas es una decisión sobre vecindad en el papel, y esa no
/// cambia al plegarlo.
pub fn collision_mesh(cp: &CreasePattern) -> CollisionMesh {
    let mut triangles = Vec::new();
    let mut edge_set: BTreeSet<(VertexId, VertexId)> = BTreeSet::new();
    for face in &cp.faces {
        for tri in cp.triangulate_face(&face.vertices) {
            triangles.push(tri);
            for e in 0..3 {
                let (a, b) = (tri[e], tri[(e + 1) % 3]);
                if a != b {
                    edge_set.insert((a.min(b), a.max(b)));
                }
            }
        }
    }
    let edges: Vec<[VertexId; 2]> = edge_set.into_iter().map(|(a, b)| [a, b]).collect();
    // El papel PLANO como referencia para agrupar (z = 0, que es como
    // `PhysicsState::rest_from_pattern` construye el reposo).
    let flat: Vec<Point3<f64>> =
        cp.vertices.iter().map(|v| Point3::new(v.position.x, v.position.y, 0.0)).collect();
    let tri_boxes: Vec<Aabb> = triangles.iter().map(|t| Aabb::swept(t, &flat, &flat)).collect();
    let edge_boxes: Vec<Aabb> = edges.iter().map(|e| Aabb::swept(e, &flat, &flat)).collect();
    CollisionMesh {
        tri_bvh: BvhTopology::build(&tri_boxes),
        edge_bvh: BvhTopology::build(&edge_boxes),
        triangles,
        edges,
    }
}

impl CollisionMesh {
    /// Malla de colisión de triángulos YA dados (la figura final de `flat_figure`), en vez de
    /// triangular las caras de un patrón. ADITIVO: `collision_mesh` no cambia.
    ///
    /// `reference` son las posiciones con las que se decide la forma de los BVH (aquí, el
    /// plano: la agrupación es una decisión sobre vecindad en el papel). Un triángulo con un
    /// índice fuera de rango se descarta antes que entrar en pánico.
    pub fn from_triangles(triangles: Vec<[VertexId; 3]>, reference: &[Point3<f64>]) -> Self {
        let triangles: Vec<[VertexId; 3]> =
            triangles.into_iter().filter(|t| t.iter().all(|&v| v < reference.len())).collect();
        let mut edge_set: BTreeSet<(VertexId, VertexId)> = BTreeSet::new();
        for tri in &triangles {
            for e in 0..3 {
                let (a, b) = (tri[e], tri[(e + 1) % 3]);
                if a != b {
                    edge_set.insert((a.min(b), a.max(b)));
                }
            }
        }
        let edges: Vec<[VertexId; 2]> = edge_set.into_iter().map(|(a, b)| [a, b]).collect();
        let tri_boxes: Vec<Aabb> =
            triangles.iter().map(|t| Aabb::swept(t, reference, reference)).collect();
        let edge_boxes: Vec<Aabb> =
            edges.iter().map(|e| Aabb::swept(e, reference, reference)).collect();
        CollisionMesh {
            tri_bvh: BvhTopology::build(&tri_boxes),
            edge_bvh: BvhTopology::build(&edge_boxes),
            triangles,
            edges,
        }
    }
}

/// Caja alineada a ejes.
#[derive(Debug, Clone, Copy)]
struct Aabb {
    lo: [f64; 3],
    hi: [f64; 3],
}

impl Aabb {
    fn empty() -> Self {
        Aabb { lo: [f64::INFINITY; 3], hi: [f64::NEG_INFINITY; 3] }
    }

    /// AABB BARRIDO de un conjunto de vértices: engloba sus posiciones en `x0` y
    /// en `x1` (toda la trayectoria lineal del subpaso).
    fn swept(indices: &[VertexId], x0: &[Point3<f64>], x1: &[Point3<f64>]) -> Self {
        let mut b = Aabb::empty();
        for &i in indices {
            for pos in [&x0[i], &x1[i]] {
                for a in 0..3 {
                    b.lo[a] = b.lo[a].min(pos[a]);
                    b.hi[a] = b.hi[a].max(pos[a]);
                }
            }
        }
        b
    }

    fn union(&self, o: &Aabb) -> Aabb {
        let mut r = *self;
        for a in 0..3 {
            r.lo[a] = r.lo[a].min(o.lo[a]);
            r.hi[a] = r.hi[a].max(o.hi[a]);
        }
        r
    }

    /// ¿Solapan (inflados por `margin`)? El solapamiento es NECESARIO para que las
    /// primitivas se toquen durante el barrido: descartar los no-solapados nunca
    /// pierde una colisión.
    fn overlaps(&self, o: &Aabb, margin: f64) -> bool {
        (0..3).all(|k| self.lo[k] - margin <= o.hi[k] && o.lo[k] - margin <= self.hi[k])
    }

    fn centroid(&self, axis: usize) -> f64 {
        0.5 * (self.lo[axis] + self.hi[axis])
    }

    fn longest_axis(&self) -> usize {
        let ext = [self.hi[0] - self.lo[0], self.hi[1] - self.lo[1], self.hi[2] - self.lo[2]];
        let mut a = 0;
        if ext[1] > ext[a] {
            a = 1;
        }
        if ext[2] > ext[a] {
            a = 2;
        }
        a
    }
}

/// Nodo de BVH SIN su caja: HOJA si `count > 0` (rango `[start, start+count)` en
/// `order`), INTERNO si `count == 0` (hijos `left`/`right`).
///
/// La caja va aparte a propósito: ver [`BvhTopology`].
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct BvhNode {
    left: usize,
    right: usize,
    start: usize,
    count: usize,
    /// Índice de primitiva MÁS ALTO de todo el subárbol.
    ///
    /// Está aquí para que el barrido arista–arista pueda podar de un golpe las
    /// ramas enteras que solo contienen pares ya visitados: recorriendo las
    /// aristas en orden, al llegar a la `i` no interesa ninguna `j ≤ i`. Sin
    /// esto se recorría el árbol COMPLETO por cada arista y se tiraba la mitad
    /// de los resultados en un `continue`.
    max_prim: usize,
}

const BVH_LEAF: usize = 4;

/// La FORMA del BVH: qué primitiva cae en qué hoja y cómo se agrupan las hojas.
/// Sin cajas.
///
/// Acelera el broad-phase de O(n²) a ~O(n log n) SIN cambiar el conjunto de
/// pares — la query filtra cada hoja por su AABB individual, así que devuelve
/// exactamente lo mismo que un barrido por fuerza bruta.
///
/// # Por qué la forma va separada de las cajas, que es lo que importa
///
/// Las cajas cambian en CADA paso de simulación (son AABB barridos: dependen de
/// dónde estaba y dónde estará cada primitiva). La forma del árbol, no: agrupar
/// las primitivas es una decisión sobre la VECINDAD en el papel, y en el papel
/// los vecinos siguen siendo vecinos por mucho que se pliegue.
///
/// Antes esto iba junto y el árbol se reconstruía entero en cada llamada, con
/// sus ordenaciones por centroide en cada nivel. Y no era un detalle: medido
/// sobre una rejilla 9×9 (162 triángulos), el broad-phase se llevaba **el 100 %
/// del tiempo de la CCD** —498 µs de 493, con el narrow-phase en el ruido—
/// porque los candidatos reales son un puñado y construir el árbol es lo caro.
///
/// Ahora la forma se decide UNA VEZ, con el papel plano ([`collision_mesh`]), y
/// cada paso solo REAJUSTA las cajas de abajo arriba: O(n), sin ordenar y sin
/// recursión.
///
/// # Lo que esto NO cambia
///
/// El conjunto de pares, que es lo único que la CCD promete. Un árbol construido
/// para el papel plano va perdiendo calidad según el papel se dobla —las cajas
/// se solapan más y se podan menos ramas—, pero eso solo cuesta candidatos de
/// más que el filtro por hoja descarta igual. La corrección no depende de la
/// forma del árbol, y el test de equivalencia contra fuerza bruta lo certifica.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct BvhTopology {
    nodes: Vec<BvhNode>,
    order: Vec<usize>,
}

impl BvhTopology {
    /// Decide la forma del árbol por median-split DETERMINISTA sobre el
    /// centroide de `boxes` en el eje más largo.
    fn build(boxes: &[Aabb]) -> BvhTopology {
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        let mut nodes = Vec::new();
        if !boxes.is_empty() {
            BvhTopology::build_node(&mut nodes, &mut order, boxes, 0, boxes.len());
        }
        BvhTopology { nodes, order }
    }

    fn build_node(
        nodes: &mut Vec<BvhNode>,
        order: &mut [usize],
        boxes: &[Aabb],
        start: usize,
        end: usize,
    ) -> usize {
        let idx = nodes.len();
        nodes.push(BvhNode { left: 0, right: 0, start, count: end - start, max_prim: 0 });
        if end - start <= BVH_LEAF {
            nodes[idx].max_prim = order[start..end].iter().copied().max().unwrap_or(0);
            return idx; // hoja
        }
        let mut aabb = Aabb::empty();
        for &p in &order[start..end] {
            aabb = aabb.union(&boxes[p]);
        }
        // Partición determinista por centroide en el eje más largo (desempate por
        // índice de primitiva, para que el árbol sea función solo del conjunto).
        let axis = aabb.longest_axis();
        order[start..end].sort_unstable_by(|&a, &b| {
            boxes[a]
                .centroid(axis)
                .partial_cmp(&boxes[b].centroid(axis))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.cmp(&b))
        });
        let mid = start + (end - start) / 2;
        let left = BvhTopology::build_node(nodes, order, boxes, start, mid);
        let right = BvhTopology::build_node(nodes, order, boxes, mid, end);
        nodes[idx].count = 0; // interno
        nodes[idx].left = left;
        nodes[idx].right = right;
        nodes[idx].max_prim = nodes[left].max_prim.max(nodes[right].max_prim);
        idx
    }

    /// Recalcula en `out` la caja de cada nodo para las `boxes` de ESTE paso.
    ///
    /// De abajo arriba en una sola pasada, recorriendo los nodos al revés: como
    /// [`Self::build_node`] empuja el padre ANTES que sus hijos, todo hijo tiene
    /// índice mayor que su padre, y al llegar a un nodo interno sus dos hijos ya
    /// están calculados. Sin recursión y sin pila.
    fn refit(&self, boxes: &[Aabb], out: &mut Vec<Aabb>) {
        out.clear();
        out.resize(self.nodes.len(), Aabb::empty());
        for i in (0..self.nodes.len()).rev() {
            let n = self.nodes[i];
            out[i] = if n.count > 0 {
                let mut b = Aabb::empty();
                for &p in &self.order[n.start..n.start + n.count] {
                    b = b.union(&boxes[p]);
                }
                b
            } else {
                debug_assert!(
                    n.left > i && n.right > i,
                    "el reajuste de abajo arriba exige que todo hijo vaya DESPUES de su \
                     padre; el nodo {i} tiene hijos {} y {}",
                    n.left,
                    n.right
                );
                out[n.left].union(&out[n.right])
            };
        }
    }

    /// Añade a `out` las primitivas cuyo AABB solapa `q` (filtro exacto por hoja).
    ///
    /// `min_prim` descarta las primitivas de índice menor: sirve para que el
    /// barrido arista–arista pida solo los pares que aún no ha visitado, podando
    /// subárboles enteros por [`BvhNode::max_prim`]. Con `0` no descarta nada.
    ///
    /// `stack` entra de fuera para poder REUSARLO: esta función se llama una vez
    /// por vértice y una por arista, y reservar una pila nueva en cada llamada
    /// eran cientos de reservas por paso de simulación.
    #[allow(clippy::too_many_arguments)]
    fn query(
        &self,
        node_boxes: &[Aabb],
        boxes: &[Aabb],
        q: &Aabb,
        margin: f64,
        min_prim: usize,
        stack: &mut Vec<usize>,
        out: &mut Vec<usize>,
    ) {
        if self.nodes.is_empty() {
            return;
        }
        stack.clear();
        stack.push(0usize);
        while let Some(ni) = stack.pop() {
            let node = self.nodes[ni];
            if node.max_prim < min_prim || !node_boxes[ni].overlaps(q, margin) {
                continue;
            }
            if node.count > 0 {
                for &p in &self.order[node.start..node.start + node.count] {
                    if p >= min_prim && boxes[p].overlaps(q, margin) {
                        out.push(p);
                    }
                }
            } else {
                stack.push(node.left);
                stack.push(node.right);
            }
        }
    }
}

/// Par candidato vértice–cara: `(vértice, índice de triángulo)`.
pub type VfPair = (VertexId, usize);
/// Par candidato arista–arista: `(índice de arista i, índice de arista j)`, `i < j`.
pub type EePair = (usize, usize);

/// Pares candidatos del broad-phase (tras filtro AABB barrido + topológico), vía
/// BVH. Público para certificar por EQUIVALENCIA que el BVH devuelve el MISMO
/// conjunto de pares que la fuerza bruta. Ambos vectores ORDENADOS (determinista).
pub fn broad_phase_candidates(
    mesh: &CollisionMesh,
    x0: &[Point3<f64>],
    x1: &[Point3<f64>],
) -> (Vec<VfPair>, Vec<EePair>) {
    let margin = 0.0;
    let tri_boxes: Vec<Aabb> = mesh.triangles.iter().map(|t| Aabb::swept(t, x0, x1)).collect();
    let edge_boxes: Vec<Aabb> = mesh.edges.iter().map(|e| Aabb::swept(e, x0, x1)).collect();
    // Los árboles ya tienen forma (la trae la malla): aquí solo se les ponen al
    // día las cajas. Ver [`BvhTopology`].
    let mut tri_nodes = Vec::new();
    let mut edge_nodes = Vec::new();
    mesh.tri_bvh.refit(&tri_boxes, &mut tri_nodes);
    mesh.edge_bvh.refit(&edge_boxes, &mut edge_nodes);

    let mut hits = Vec::new();
    let mut stack = Vec::new();

    // Vertex–Face: cada vértice contra los triángulos que su AABB toca, salvo los
    // que lo contienen (adyacentes).
    let mut vf = Vec::new();
    for v in 0..x0.len() {
        let vbox = Aabb::swept(&[v], x0, x1);
        hits.clear();
        mesh.tri_bvh.query(&tri_nodes, &tri_boxes, &vbox, margin, 0, &mut stack, &mut hits);
        for &ti in &hits {
            if !mesh.triangles[ti].contains(&v) {
                vf.push((v, ti));
            }
        }
    }

    // Edge–Edge: pares (i, j) con i < j que no comparten vértice.
    let mut ee = Vec::new();
    for (i, e1) in mesh.edges.iter().enumerate() {
        hits.clear();
        // Solo los pares NUEVOS: `i + 1` en adelante. La poda por subárbol es lo
        // que evita recorrer el árbol entero para tirar luego media cosecha.
        mesh.edge_bvh.query(
            &edge_nodes,
            &edge_boxes,
            &edge_boxes[i],
            margin,
            i + 1,
            &mut stack,
            &mut hits,
        );
        for &j in &hits {
            let e2 = &mesh.edges[j];
            if !(e1.contains(&e2[0]) || e1.contains(&e2[1])) {
                ee.push((i, j));
            }
        }
    }

    vf.sort_unstable();
    ee.sort_unstable();
    (vf, ee)
}

/// Qué dos primitivas están en contacto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactKind {
    /// Un vértice contra una cara.
    VertexFace,
    /// Dos aristas cruzándose.
    EdgeEdge,
}

/// Un par de primitivas más juntas que el grosor del papel.
///
/// Solo lleva ÍNDICES: la geometría (punto más cercano, normal, pesos) se
/// recalcula al resolverlo, porque las posiciones cambian dentro del propio
/// barrido de Gauss-Seidel y un contacto con la geometría congelada empujaría
/// hacia donde las capas ya no están.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contact {
    /// `VertexFace`: `[v, t0, t1, t2]`. `EdgeEdge`: `[e1a, e1b, e2a, e2b]`.
    pub nodes: [VertexId; 4],
    pub kind: ContactKind,
}

/// Pares de primitivas separadas por MENOS de `gap` en la configuración `pos`.
///
/// # Por qué esto existe aparte de [`first_time_of_impact`]
///
/// Porque son dos preguntas distintas y antes solo se hacía una. La CCD
/// pregunta «¿este MOVIMIENTO atraviesa algo?» y su respuesta solo sabe frenar.
/// Esta pregunta es «¿este ESTADO tiene capas encima unas de otras?», y su
/// respuesta se puede RESOLVER: el solver la convierte en un constraint que las
/// separa (ver `physics::solve_contacts`). Sin ella el contacto no era una
/// fuerza sino un freno, el pliegue seguía metiendo las capas una dentro de otra
/// cada paso, y la separación resbalaba hacia cero hasta cruzarse.
///
/// Mismo broad-phase por BVH y mismos filtros topológicos que
/// [`broad_phase_candidates`] —adyacentes fuera—, con las cajas infladas por
/// Epsilon del test de Möller al preguntar si una forma se atraviesa.
///
/// El mismo valor con el que se venía preguntando desde `physics`: mover esto
/// cambia el veredicto de no-penetración de las bandas de afinado, así que va
/// nombrado y en un solo sitio.
const SELF_INTERSECT_EPS: f64 = 1e-12;

/// ¿Se atraviesa esta forma a sí misma? Möller entre triángulos NO adyacentes.
///
/// # Por qué esto vive aquí y no donde se usa
///
/// Porque el BVH vive aquí. La pregunta se hacía con un doble bucle sobre los
/// `T(T-1)/2` pares, y la malla YA lleva construido el árbol de triángulos
/// (`CollisionMesh::tri_bvh`, decidido una vez sobre el papel plano): la fase
/// amplia estaba pagada y sin enchufar.
///
/// El descarte no puede perder nada: que dos AABB solapen es NECESARIO para que
/// los triángulos se corten, y [`Aabb::overlaps`] cuenta como solape el contacto
/// exacto. `min_prim = a + 1` pide solo los pares aún no visitados —igual que el
/// `(a+1)..` de la fuerza bruta— y de paso poda subárboles enteros por
/// [`BvhNode::max_prim`]. La corrección NO se sostiene en que sea más rápido: se
/// certifica por EQUIVALENCIA contra la fuerza bruta en
/// `engine/tests/self_intersect_test.rs`, igual que [`broad_phase_candidates`].
///
/// Queda UNA diferencia teórica, y conviene decirla: `moller_intersect` reporta
/// `Penetrating` para triángulos DEGENERADOS como fail-safe de la Fase 0, así
/// que un triángulo de área nula «penetra» hasta a otro que esté lejos — y ese
/// par la caja lo descarta. Con papel isométrico no puede pasar, porque las
/// barras conservan el área de cada triángulo.
pub fn self_intersects(mesh: &CollisionMesh, pos: &[Point3<f64>]) -> bool {
    use crate::collision::{moller_intersect, IntersectResult};
    let tri_boxes: Vec<Aabb> = mesh.triangles.iter().map(|t| Aabb::swept(t, pos, pos)).collect();
    let mut tri_nodes = Vec::new();
    mesh.tri_bvh.refit(&tri_boxes, &mut tri_nodes);

    let mut hits = Vec::new();
    let mut stack = Vec::new();
    let tri = |x: [VertexId; 3]| [pos[x[0]], pos[x[1]], pos[x[2]]];
    for (a, ta) in mesh.triangles.iter().enumerate() {
        hits.clear();
        mesh.tri_bvh.query(
            &tri_nodes,
            &tri_boxes,
            &tri_boxes[a],
            0.0,
            a + 1,
            &mut stack,
            &mut hits,
        );
        for &b in &hits {
            let tb = mesh.triangles[b];
            if ta.iter().any(|v| tb.contains(v)) {
                continue; // adyacentes: se tocan por definición
            }
            if moller_intersect(&tri(*ta), &tri(tb), SELF_INTERSECT_EPS)
                == IntersectResult::Penetrating
            {
                return true;
            }
        }
    }
    false
}

/// `gap` para cazar el contacto ANTES de que sea penetración. Determinista y
/// ordenado.
pub fn active_contacts(mesh: &CollisionMesh, pos: &[Point3<f64>], gap: f64) -> Vec<Contact> {
    let tri_boxes: Vec<Aabb> = mesh.triangles.iter().map(|t| Aabb::swept(t, pos, pos)).collect();
    let edge_boxes: Vec<Aabb> = mesh.edges.iter().map(|e| Aabb::swept(e, pos, pos)).collect();
    let mut tri_nodes = Vec::new();
    let mut edge_nodes = Vec::new();
    mesh.tri_bvh.refit(&tri_boxes, &mut tri_nodes);
    mesh.edge_bvh.refit(&edge_boxes, &mut edge_nodes);

    let mut out = Vec::new();
    let mut hits = Vec::new();
    let mut stack = Vec::new();

    for v in 0..pos.len() {
        let vbox = Aabb::swept(&[v], pos, pos);
        hits.clear();
        mesh.tri_bvh.query(&tri_nodes, &tri_boxes, &vbox, gap, 0, &mut stack, &mut hits);
        hits.sort_unstable();
        for &ti in &hits {
            let t = mesh.triangles[ti];
            if t.contains(&v) {
                continue;
            }
            if point_triangle_distance(&pos[v], &pos[t[0]], &pos[t[1]], &pos[t[2]]) < gap {
                out.push(Contact { nodes: [v, t[0], t[1], t[2]], kind: ContactKind::VertexFace });
            }
        }
    }

    for (i, e1) in mesh.edges.iter().enumerate() {
        hits.clear();
        mesh.edge_bvh.query(
            &edge_nodes,
            &edge_boxes,
            &edge_boxes[i],
            gap,
            i + 1,
            &mut stack,
            &mut hits,
        );
        hits.sort_unstable();
        for &j in &hits {
            let e2 = &mesh.edges[j];
            if e1.contains(&e2[0]) || e1.contains(&e2[1]) {
                continue;
            }
            if segment_segment_distance(&pos[e1[0]], &pos[e1[1]], &pos[e2[0]], &pos[e2[1]]) < gap {
                out.push(Contact {
                    nodes: [e1[0], e1[1], e2[0], e2[1]],
                    kind: ContactKind::EdgeEdge,
                });
            }
        }
    }
    out
}

/// Primer tiempo de impacto del papel entero al moverse de `x0` a `x1`.
///
/// Broad-phase por BVH ([`broad_phase_candidates`]) → narrow-phase
/// ([`vertex_face_toi`] y [`edge_edge_toi`]) sobre los pares candidatos.
/// Agregación CONSERVADORA: cualquier `Indeterminate` domina (frenar/refinar),
/// si no el menor `toi`.
pub fn first_time_of_impact(
    mesh: &CollisionMesh,
    x0: &[Point3<f64>],
    x1: &[Point3<f64>],
    params: &CcdParams,
) -> CcdResult {
    let (vf, ee) = broad_phase_candidates(mesh, x0, x1);

    let mut min_toi: Option<f64> = None;
    let mut indeterminate = false;
    let mut consider = |res: CcdResult| match res {
        CcdResult::Collision { toi } => {
            min_toi = Some(min_toi.map_or(toi, |m: f64| m.min(toi)));
        }
        CcdResult::Indeterminate => indeterminate = true,
        CcdResult::Safe => {}
    };

    for (v, ti) in vf {
        let t = mesh.triangles[ti];
        consider(vertex_face_toi(
            &x0[v], &x1[v], &x0[t[0]], &x1[t[0]], &x0[t[1]], &x1[t[1]], &x0[t[2]], &x1[t[2]],
            params,
        ));
    }
    for (i, j) in ee {
        let (e1, e2) = (mesh.edges[i], mesh.edges[j]);
        consider(edge_edge_toi(
            &x0[e1[0]], &x1[e1[0]], &x0[e1[1]], &x1[e1[1]], &x0[e2[0]], &x1[e2[0]], &x0[e2[1]],
            &x1[e2[1]], params,
        ));
    }

    if indeterminate {
        CcdResult::Indeterminate
    } else if let Some(toi) = min_toi {
        CcdResult::Collision { toi }
    } else {
        CcdResult::Safe
    }
}
