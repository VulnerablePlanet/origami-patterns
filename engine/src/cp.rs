//! Tipos núcleo del crease pattern y utilidades geométricas básicas.
//!
//! Convención de signo del ángulo de pliegue (`target_fold_angle`):
//! valle positivo, montaña negativo. Ver `docs/cp-format.md`.

use nalgebra::Point2;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Identificador de vértice dentro de un `CreasePattern`.
pub type VertexId = usize;
/// Identificador de crease (arista) dentro de un `CreasePattern`.
pub type CreaseId = usize;
/// Identificador de cara (panel) dentro de un `CreasePattern`.
pub type FaceId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CreaseAssignment {
    Mountain,
    Valley,
    Border,
    /// Arista auxiliar de triangulación: no es un pliegue real.
    Flat,
    /// Corte kirigami (Fase 6.2): frontera LIBRE interior — el papel se
    /// separa físicamente a lo largo de la arista. No es pliegue (no cuenta
    /// para Maekawa) y sus vértices son de frontera (Kawasaki y el cierre de
    /// lazos no aplican ahí). En la salida de `planar::planarize*` cada
    /// corte aparece como DOS creases coincidentes — un labio por cara
    /// adyacente, cada labio con UNA sola cara — resultado de la cirugía de
    /// duplicación de vértices (ADR-0003): así el solver barra-bisagra no
    /// propaga ninguna restricción a través del corte sin necesitar ningún
    /// caso especial.
    Cut,
}

impl CreaseAssignment {
    /// Indica si la arista es un pliegue real (cuenta para Maekawa).
    pub fn is_fold(self) -> bool {
        matches!(self, CreaseAssignment::Mountain | CreaseAssignment::Valley)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vertex {
    /// Posición en el papel sin plegar (estado plano de referencia).
    pub position: Point2<f64>,
    /// Los vértices de borde quedan excluidos de Kawasaki/Maekawa.
    pub is_boundary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Crease {
    pub v0: VertexId,
    pub v1: VertexId,
    pub assignment: CreaseAssignment,
    /// Ángulo diédrico objetivo en radianes, con signo (valle +, montaña −).
    /// 0.0 para aristas `Border`/`Flat`.
    #[serde(default)]
    pub target_fold_angle: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Face {
    /// Vértices del polígono en orden antihorario (CCW). La triangulación
    /// para barra-bisagra y Möller es interna al engine.
    pub vertices: Vec<VertexId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreasePattern {
    pub vertices: Vec<Vertex>,
    pub creases: Vec<Crease>,
    pub faces: Vec<Face>,
}

#[derive(Debug, Error)]
pub enum CpError {
    #[error("JSON inválido: {0}")]
    Json(#[from] serde_json::Error),
    #[error("índice de vértice fuera de rango en crease {crease}: {vertex}")]
    VertexOutOfRange { crease: CreaseId, vertex: VertexId },
    #[error("crease degenerada (v0 == v1) en índice {0}")]
    DegenerateCrease(CreaseId),
}

/// Un triángulo cuya área (doble) es menor que esta fracción del cuadrado del
/// lado mayor de su cara se considera PLANO. Ver
/// [`CreasePattern::triangulate_face`].
const FLAT_TRIANGLE_RATIO: f64 = 1e-9;

impl CreasePattern {
    /// Triángulos de una cara (polígono simple en el orden de `vertices`), SIN
    /// triángulos planos y con el sentido de giro de la cara.
    ///
    /// Es la triangulación que comparten la física (barras y bisagras) y la
    /// detección de colisiones: si discreparan, unas rigidizarían una diagonal y
    /// otras otra.
    ///
    /// # Por qué no basta el abanico
    ///
    /// Las caras de un patrón en rejilla tienen vértices en MITAD de sus lados
    /// (donde acaba una línea vecina), y el abanico desde el primer vértice une
    /// tres puntos alineados: un triángulo de área cero, sin normal. Medido con
    /// el GenericMan16 de la comunidad: con esos triángulos el integrador
    /// proponía saltos de 34 unidades con el plegado a cero y la CCD rechazaba
    /// TODOS los pasos, así que el papel no se movía.
    ///
    /// # Qué hace
    ///
    /// Si el abanico no tiene triángulos planos ni del revés (los hay si la cara
    /// es cóncava, como la media luna entre dos óvalos: se solapan y se salen),
    /// devuelve el abanico TAL CUAL: los patrones que ya funcionaban no cambian
    /// ni un bit. Si tiene alguno, recorta OREJAS (un vértice cuyo triángulo con sus vecinos tiene área
    /// del mismo signo que la cara y no contiene a ningún otro vértice), y
    /// nunca recorta una plana: los vértices alineados siguen en la malla —las
    /// caras vecinas los necesitan— pero unidos por diagonales con área.
    pub fn triangulate_face(&self, vertices: &[VertexId]) -> Vec<[VertexId; 3]> {
        let fan: Vec<[VertexId; 3]> = (1..vertices.len().saturating_sub(1))
            .map(|t| [vertices[0], vertices[t], vertices[t + 1]])
            .collect();
        let pos = |v: VertexId| self.vertices[v].position;
        let area2 = |a: VertexId, b: VertexId, c: VertexId| {
            let (pa, pb, pc) = (pos(a), pos(b), pos(c));
            (pb.x - pa.x) * (pc.y - pa.y) - (pc.x - pa.x) * (pb.y - pa.y)
        };
        // Escala de la cara, para que «plano» sea relativo a su tamaño.
        let lado = vertices
            .iter()
            .zip(vertices.iter().cycle().skip(1))
            .map(|(&a, &b)| (pos(b) - pos(a)).norm())
            .fold(0.0_f64, f64::max);
        let plano = |a2: f64| a2.abs() <= FLAT_TRIANGLE_RATIO * lado * lado;
        // Signo de la cara (shoelace): las orejas tienen que girar igual.
        let n = vertices.len();
        let signo = (0..n)
            .map(|k| {
                let (a, b) = (pos(vertices[k]), pos(vertices[(k + 1) % n]));
                a.x * b.y - b.x * a.y
            })
            .sum::<f64>()
            .signum();
        let sirve = |t: &[VertexId; 3]| {
            let a2 = area2(t[0], t[1], t[2]);
            !plano(a2) && a2.signum() == signo
        };
        if fan.iter().all(sirve) {
            return fan;
        }
        let dentro = |p: Point2<f64>, a: VertexId, b: VertexId, c: VertexId| {
            let (pa, pb, pc) = (pos(a), pos(b), pos(c));
            let cruz = |o: Point2<f64>, u: Point2<f64>, w: Point2<f64>| {
                (u.x - o.x) * (w.y - o.y) - (w.x - o.x) * (u.y - o.y)
            };
            let (d1, d2, d3) = (cruz(pa, pb, p), cruz(pb, pc, p), cruz(pc, pa, p));
            // Dentro o SOBRE el borde: un vértice alineado sobre la diagonal
            // también impide la oreja (la dejaría plana por el otro lado).
            d1 * signo >= 0.0 && d2 * signo >= 0.0 && d3 * signo >= 0.0
        };
        let mut resto: Vec<VertexId> = vertices.to_vec();
        let mut tris = Vec::with_capacity(n.saturating_sub(2));
        // CALIDAD de un triángulo: su área frente a la suma de los cuadrados de
        // sus lados (máxima para el equilátero, cero para el plano).
        let calidad = |a: VertexId, b: VertexId, c: VertexId| {
            let (pa, pb, pc) = (pos(a), pos(b), pos(c));
            let lados =
                (pb - pa).norm_squared() + (pc - pb).norm_squared() + (pa - pc).norm_squared();
            area2(a, b, c).abs() / lados.max(f64::MIN_POSITIVE)
        };
        while resto.len() > 3 {
            let m = resto.len();
            // La oreja de MEJOR calidad, no la primera que valga. Elegir la
            // primera es voraz y deja las astillas para el final: con una cara
            // real del GenericMan16 (un trapecio con vértices a media diagonal)
            // el último resto eran tres puntos de una diagonal, área 9,5e-9 en
            // una cara de 292 de lado.
            let oreja = (0..m)
                .filter(|&i| {
                    let (a, b, c) = (resto[(i + m - 1) % m], resto[i], resto[(i + 1) % m]);
                    let a2 = area2(a, b, c);
                    !plano(a2)
                        && a2.signum() == signo
                        && resto
                            .iter()
                            .filter(|&&v| v != a && v != b && v != c)
                            .all(|&v| !dentro(pos(v), a, b, c))
                })
                .max_by(|&i, &j| {
                    let q =
                        |k: usize| calidad(resto[(k + m - 1) % m], resto[k], resto[(k + 1) % m]);
                    q(i).total_cmp(&q(j))
                });
            // Un polígono simple siempre tiene una oreja; si por redondeo no se
            // encuentra, el abanico es mejor que nada.
            let Some(i) = oreja else {
                return fan;
            };
            tris.push([resto[(i + m - 1) % m], resto[i], resto[(i + 1) % m]]);
            resto.remove(i);
        }
        tris.push([resto[0], resto[1], resto[2]]);
        tris
    }

    /// Deserializa y valida la integridad estructural (índices en rango,
    /// aristas no degeneradas). Esta es la puerta de entrada de cualquier
    /// candidato serializado (incluidos los del ai-service).
    pub fn from_json_str(json: &str) -> Result<Self, CpError> {
        let cp: CreasePattern = serde_json::from_str(json)?;
        cp.check_integrity()?;
        Ok(cp)
    }

    fn check_integrity(&self) -> Result<(), CpError> {
        let n = self.vertices.len();
        for (i, c) in self.creases.iter().enumerate() {
            if c.v0 >= n {
                return Err(CpError::VertexOutOfRange { crease: i, vertex: c.v0 });
            }
            if c.v1 >= n {
                return Err(CpError::VertexOutOfRange { crease: i, vertex: c.v1 });
            }
            if c.v0 == c.v1 {
                return Err(CpError::DegenerateCrease(i));
            }
        }
        Ok(())
    }

    /// Vértices interiores: donde aplican Kawasaki y Maekawa.
    pub fn interior_vertices(&self) -> impl Iterator<Item = VertexId> + '_ {
        self.vertices.iter().enumerate().filter(|(_, v)| !v.is_boundary).map(|(i, _)| i)
    }

    /// Creases incidentes a `v`, ordenadas por ángulo polar de su dirección saliente.
    pub fn vertex_star(&self, v: VertexId) -> Vec<CreaseId> {
        let mut star: Vec<(f64, CreaseId)> = self
            .creases
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                let other = if c.v0 == v {
                    Some(c.v1)
                } else if c.v1 == v {
                    Some(c.v0)
                } else {
                    None
                }?;
                let d = self.vertices[other].position - self.vertices[v].position;
                Some((d.y.atan2(d.x), i))
            })
            .collect();
        star.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        star.into_iter().map(|(_, i)| i).collect()
    }

    /// Ángulos sectoriales alrededor de `v` (entre creases consecutivas, en
    /// radianes), considerando TODAS las aristas incidentes.
    pub fn sector_angles(&self, v: VertexId) -> Vec<f64> {
        self.sector_angles_where(v, |_| true)
    }

    /// Ángulos sectoriales alrededor de `v` ignorando aristas `Flat` de
    /// triangulación: una arista auxiliar no divide un sector real. Es la
    /// entrada correcta para Kawasaki.
    pub fn fold_sector_angles(&self, v: VertexId) -> Vec<f64> {
        self.sector_angles_where(v, |c| c.assignment != CreaseAssignment::Flat)
    }

    fn sector_angles_where(&self, v: VertexId, include: impl Fn(&Crease) -> bool) -> Vec<f64> {
        use std::f64::consts::TAU;
        let mut angles: Vec<f64> = self
            .creases
            .iter()
            .filter(|c| include(c))
            .filter_map(|c| {
                let other = if c.v0 == v {
                    Some(c.v1)
                } else if c.v1 == v {
                    Some(c.v0)
                } else {
                    None
                }?;
                let d = self.vertices[other].position - self.vertices[v].position;
                Some(d.y.atan2(d.x))
            })
            .collect();
        angles.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = angles.len();
        (0..n)
            .map(|i| {
                let a = angles[i];
                let b = angles[(i + 1) % n];
                let mut s = b - a;
                if s <= 0.0 {
                    s += TAU;
                }
                s
            })
            .collect()
    }
}
