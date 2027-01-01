//! Pista de plegado: la animación del papel plano a la figura final (cambio
//! `estado-plano-con-capas`, lote «pista»).
//!
//! La barra de plegado de la vista 3D va de 0 (papel plano) a 1 (la figura certificada). Este
//! módulo precalcula esa pista a partir de la figura final: [`FoldTrackJob`] corre DESPUÉS de
//! certificarla (`FinalFigureJob`) y produce un [`FoldTrack`] con fotogramas por nodo de una
//! malla común.
//!
//! # Cómo se genera (medido en el spike `barra-hasta-el-final`)
//!
//! * Malla FINA de la figura, deduplicada por punto de papel (`mesh`).
//! * Energía cuasiestática de barras, área y bisagras de Bridson con ángulo objetivo
//!   `θ*(t) = t·θ_fig` en todos los pliegues; las bisagras de cara y los largos de reposo van
//!   del papel a la figura con `t⁴` (`model`). t = 1 es EXACTAMENTE la figura, con energía 0.
//! * La pista se DESPLIEGA desde la figura (t de 1 a 0) y se reproduce al revés: plegar hacia
//!   delante cae en la rama equivocada en el punto singular del plano. Gauss-Newton con
//!   Marquardt y Armijo, Cholesky en perfil con orden RCM (`math`).
//! * Fotogramas con a lo sumo 1 %·D de desplazamiento; cuando el equilibrio SALTA se insertan los
//!   iterados de la relajación como fotogramas (camino continuo, no equilibrio).
//! * El traspaso (par de triángulos no vecinos que se atraviesan, Möller estricto) se MIDE por
//!   fotograma y se guarda para marcarlo en pantalla. Se admite durante el movimiento en los
//!   patrones complejos; en el estado final (t = 1) no (`metrics.pen_end`, siempre estricto). En
//!   la pista POR ETAPAS solo se marca el par cuyo corte supera 5 grosores y que no se toca en
//!   ninguno de los dos hitos de su tramo (`staged::Marks`).
//!
//! # Cuándo hay pista
//!
//! [`TrackStatus::Complete`]: t = 0 es el papel plano (RMS ≤ [`FLAT_RMS_MAX`]·D), t = 1 es la
//! figura y ningún salto entre fotogramas supera [`CONTINUITY_MAX`]·D. En los patrones
//! complejos (grulla, GenericMan16, Bookman) el desplegado proporcional se BLOQUEA en un mínimo
//! local lejos del plano y cuesta cientos de segundos: el generador se RINDE antes con
//! [`TrackStatus::Unavailable`] (presupuesto de trabajo, ver [`DEFAULT_WORK_CAP`]) y, si el
//! desplegado termina bloqueado, dice qué pliegues no abrieron.
//!
//! # Trabajo acotado y cancelación
//!
//! Igual que `FinalFigureJob`: [`FoldTrackJob::step`] avanza una cantidad de UNIDADES de trabajo
//! (nunca tiempo) y la unidad atómica es una iteración de Gauss-Newton (una factorización), una
//! medida de fotograma o la construcción de la malla. El resultado NO depende del troceo
//! (`step(1)` ≡ `step(u64::MAX)` bit a bit) y cancelar es soltar el job.
//!
//! # Convenio de z (el UNICO sitio donde se documenta)
//!
//! La pista sale en el CONVENIO DE LA FIGURA: coordenadas del plano plegado `(x, y)` con
//! `z = k·grosor` hacia arriba; en t = 1 las caras que no están volteadas
//! (`FinalFigure::face_flipped`) miran a +z. En t = 0 el papel está plano en z ≈ 0 con su
//! anverso hacia +z (los triángulos de la malla son antihorarios en el papel, así que sus
//! normales en t = 0 apuntan a +z) y movido RÍGIDAMENTE respecto del papel sin plegar: la pista
//! no ancla ningún nodo y el mejor ajuste rígido al papel tiene RMS ≈ 0 (`metrics.rms_flat`).
//! La física y el visor usan el mismo sistema (z hacia arriba, anverso a +z): NO hace falta
//! convertir z; solo hay que llevar el movimiento rígido del t = 0 de la pista al papel del
//! visor si se quiere superponer, y eso lo da [`FoldTrack::rigid_to_paper`], la única conversión
//! que existe. En el diedro de Bridson de esta malla un VALLE es un ángulo NEGATIVO y una
//! MONTAÑA uno positivo.

mod approx;
mod bridge;
mod cut;
#[doc(hidden)]
pub mod facets;
pub(crate) mod math;
pub(crate) mod measure;
mod mesh;
mod model;
mod quick;
mod stage;
mod staged;

pub(crate) use mesh::paper_diagonal as paper_diagonal_of;
pub use mesh::MeshProblem;
pub use quick::{quick_track, QUICK_GOOD_STRAIN};

use crate::cp::CreasePattern;
use crate::flat_figure::{FinalFigure, FlatFigure};
use crate::flat_layers::job::LayerParams;
pub use crate::flat_milestones::OperationKind;
use math::{Skyline, V3};
use mesh::{build_mesh, SimMesh};
use model::{Model, Params, Relax};
use nalgebra::Matrix3;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// RMS máximo (fracción de D) del fotograma t = 0 al papel plano para dar la pista por completa.
pub const FLAT_RMS_MAX: f64 = 1e-3;
/// Desplazamiento máximo (fracción de D) entre dos fotogramas consecutivos para la pista
/// completa. El paso objetivo es 1 %.
pub const CONTINUITY_MAX: f64 = 0.02;
/// Una pista parada por el presupuesto que ya cubre hasta este `t` (o menos) se entrega como
/// `Partial`; si no, `Unavailable`.
pub const PARTIAL_MAX_T: f64 = 0.5;
/// Presupuesto de trabajo por defecto, en unidades (ver `UNIT_FLOPS`).
pub const DEFAULT_WORK_CAP: u64 = 40_000;
/// Multiplicaciones-sumas de Cholesky por unidad de trabajo.
const UNIT_FLOPS: u64 = 1_000_000;
/// Si pasado el octavo del presupuesto el gasto proyectado supera este múltiplo del
/// presupuesto, el generador se rinde sin esperar a agotarlo.
const PROJECTION_FACTOR: f64 = 3.0;
/// Ángulo (rad) por debajo del cual un pliegue cuenta como abierto.
const OPEN_ANGLE: f64 = 10.0 * std::f64::consts::PI / 180.0;

/// Tope de trabajo del modo POR ETAPAS, en unidades, contando también lo que gastó el intento de
/// una sola etapa. MEDIDO (perfil de test, motor optimizado): la grulla cuesta ~0,52 M unidades
/// (126 s de CPU). Una unidad ≈ 0,25–0,5 ms. La figura más cara de las medidas, un lagarto con 4
/// crestas en el lomo, gasta 3,01 M: con 2,5 M su colapso se queda a medias, se interpola y estira
/// el papel un 31 % en vez de un 4 % (`docs/estudio-escamas-lomo.md`).
pub const DEFAULT_STAGED_CAP: u64 = 3_500_000;

/// Parámetros públicos de [`FoldTrackJob`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldTrackParams {
    /// Tope de unidades de trabajo del intento de UNA etapa. `None` = [`DEFAULT_WORK_CAP`].
    pub work_cap: Option<u64>,
    /// ¿Pasar al modo por etapas? Solo tiene efecto con [`FoldTrackJob::with_layers`] (hacen
    /// falta las capas de la figura).
    pub staged: StageMode,
    /// Tope de unidades del modo por etapas. `None` = [`DEFAULT_STAGED_CAP`].
    pub staged_cap: Option<u64>,
    /// Empezar por la pista rápida ([`quick_track`]) y dejar la física solo para los patrones que
    /// la necesitan. Lo atiende quien lleva el cálculo (`figure-protocol`); [`FoldTrackJob`], que
    /// ES la física, no lo mira.
    pub quick: bool,
}

/// Política del modo por etapas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StageMode {
    /// Solo una etapa.
    Off,
    /// Una etapa primero; si se bloquea o cuesta demasiado (`Blocked`, `TooExpensive`,
    /// `BudgetExhausted`, `Discontinuous`), por etapas. La política por defecto: Miura y
    /// waterbomb salen en una etapa; la grulla, por etapas.
    Auto,
    /// Directamente por etapas (pruebas y mediciones).
    Always,
}

impl Default for FoldTrackParams {
    fn default() -> Self {
        FoldTrackParams { work_cap: None, staged: StageMode::Auto, staged_cap: None, quick: false }
    }
}

/// Fases del job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TrackPhase {
    /// Malla fina de la figura.
    Mesh,
    /// Desplegado de la figura al papel plano.
    Unfold,
    /// Traspaso y estirado por fotograma.
    Measure,
    /// Cadena de hitos (estados planos intermedios) del modo por etapas.
    Milestones,
    /// Malla y desplegado de una etapa entre dos hitos (ver [`FoldTrackJob::stage_progress`]).
    Stage,
}

/// Estado de [`FoldTrackJob::step`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackStep {
    /// Quedan fases. `fold_t` es el `t` por el que va el desplegado (1 al empezar, 0 al acabar):
    /// el avance es `1 - fold_t`.
    Running { phase: TrackPhase, units_done: u64, fold_t: f64 },
    /// Terminó: el resultado está en [`FoldTrackJob::outcome`].
    Done,
}

/// Por qué no hay pista completa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TrackLimit {
    /// Se agotó el presupuesto de trabajo con el desplegado en `t_reached`.
    BudgetExhausted { t_reached: f32 },
    /// Tras gastar el octavo del presupuesto, el desplegado proyectaba un coste inabordable.
    TooExpensive { t_reached: f32, projected_units: u64 },
    /// El desplegado llegó a t = 0 PERO sin abrir el papel: queda a `rms_to_plane`·D del plano.
    /// `stuck_creases` son los pliegues (índices del patrón convexificado) que no abrieron.
    Blocked { rms_to_plane: f64, stuck_creases: Vec<u32> },
    /// Un salto entre fotogramas supera [`CONTINUITY_MAX`].
    Discontinuous { disp_max: f64 },
    /// La figura certificada se atraviesa en t = 1 (no debería ocurrir).
    FigurePenetrates { pairs: u32 },
    /// No se pudo construir la malla de simulación.
    BadMesh(MeshKind),
}

/// Copia serializable de [`MeshProblem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeshKind {
    NoFlatFrame,
    Empty,
    Triangulation { cells: u32 },
}

impl From<MeshProblem> for MeshKind {
    fn from(p: MeshProblem) -> Self {
        match p {
            MeshProblem::NoFlatFrame => MeshKind::NoFlatFrame,
            MeshProblem::Empty => MeshKind::Empty,
            MeshProblem::Triangulation(n) => {
                MeshKind::Triangulation { cells: u32::try_from(n).unwrap_or(u32::MAX) }
            }
        }
    }
}

/// Veredicto de la pista.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TrackStatus {
    /// De t = 0 (papel plano) a t = 1 (la figura), continua.
    Complete,
    /// Solo cubre de `t_reached` a 1 (`metrics.t_reached`); el resto no se calculó.
    Partial { reason: TrackLimit },
    /// No hay pista: la barra debe usar la física actual.
    Unavailable { reason: TrackLimit },
}

/// Cifras de la pista (las que se declaran y vigilan en los tests).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackMetrics {
    pub nodes: u32,
    pub triangles: u32,
    pub frames: u32,
    /// Fotogramas intermedios de un salto (iterados de la relajación, no equilibrios).
    pub snap_frames: u32,
    /// Saltos del equilibrio rellenados con iterados.
    pub jumps: u32,
    /// `t` al que llegó el desplegado (0 = hasta el papel plano).
    pub t_reached: f32,
    /// RMS (fracción de D) de t = 0 al papel plano, tras el mejor movimiento rígido.
    pub rms_flat: f64,
    /// Mayor desplazamiento de un nodo entre fotogramas (fracción de D) y su `t`. En la pista
    /// rápida, entre los que se CALCULAN: en un patrón enorme se guardan menos.
    pub disp_max: f64,
    pub disp_max_t: f32,
    /// Mayor percentil 99 del estirado de arista EN VUELO (sin el fotograma t = 1, que lleva el
    /// de la propia figura) y su `t`.
    pub strain_p99_max: f64,
    pub strain_p99_max_t: f32,
    /// ¿Se midió el traspaso? (no en una pista parcial ni en una no disponible).
    pub pen_measured: bool,
    /// Fotogramas con algún traspaso y el pico de triángulos que se atraviesan en un fotograma.
    pub pen_frames: u32,
    pub pen_peak: u32,
    pub pen_peak_t: f32,
    /// Triángulos que se atraviesan en t = 1 (debe ser 0).
    pub pen_end: u32,
    pub nonmanifold_edges: u32,
    /// Resoluciones de equilibrio, pasos de Gauss-Newton, reintentos con paso menor y
    /// relajaciones que no bajaron de |g| 1e-6.
    pub solves: u32,
    pub lm_steps: u64,
    pub retries: u32,
    pub unconverged: u32,
    /// Trabajo gastado y tope.
    pub work_units: u64,
    pub work_cap: u64,
    /// Etapas de la pista (0 = una sola, sin hitos intermedios).
    pub stages: u32,
    /// Hitos de la pista por etapas, de menos a más plegado (vacío en la de una sola etapa).
    pub milestones: Vec<TrackMilestone>,
    /// Unidades de trabajo gastadas en cada etapa, en el orden de la barra (papel → figura).
    pub stage_units: Vec<u64>,
    /// Mayor percentil 99 del estirado PROPIO del movimiento de una etapa (respecto del largo de
    /// reposo interpolado entre sus dos hitos, sin el estirado que ya trae la figura de cada hito
    /// por los escalones de grosor) y mayor salto en un empalme entre etapas (fracción de D).
    pub strain_motion_p99_max: f64,
    pub seam_max: f64,
    /// La etapa que falló, si la pista por etapas no llegó (con la causa en `status`).
    pub failure: Option<StageFailure>,
    /// Los tramos que se muestran de forma APROXIMADA (el resolvedor físico no los consiguió y se
    /// sustituyeron por un movimiento geométrico entre sus dos hitos), en el orden de la barra.
    /// Vacío en toda pista cuyos tramos son físicos.
    pub approximate: Vec<ApproxSegment>,
    /// ¿Es la pista RÁPIDA ([`quick_track`]: placas rígidas) y no la del resolvedor físico?
    pub quick: bool,
    /// ¿Es una pista rápida que la física aún no ha llegado a afinar (salió antes, se canceló)?
    pub unrefined: bool,
    /// Solo en un patrón con pliegues curvos: hasta dónde llegó el papel y por qué no más
    /// ([`crate::curved_fold`]). Su último fotograma no es una figura plana.
    pub curved: Option<crate::curved_fold::CurvedFold>,
}

/// Un tramo de la pista que se muestra de forma APROXIMADA: un movimiento geométrico entre dos
/// hitos planos certificados, no el resultado del resolvedor físico (ver `approx`). El papel puede
/// atravesarse y estirarse durante el tramo; los dos hitos (y por tanto el estado final) son
/// exactos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApproxSegment {
    /// Etapa (1 = la primera de la barra, desde el papel; la misma numeración que
    /// [`StageFailure::stage`]) y total de etapas.
    pub stage: u32,
    pub stages: u32,
    /// Primer y último fotograma del tramo (ambos incluidos): los dos hitos.
    pub frame_first: u32,
    pub frame_last: u32,
    /// La operación del tramo (qué se plegaba) y sus pliegues y caras (índices del patrón
    /// CONVEXIFICADO, como en [`TrackMilestone`]).
    pub op: Option<OperationKind>,
    pub creases: Vec<u32>,
    pub faces: Vec<u32>,
    /// Por qué el camino físico no llegó: la causa que ya calcula el modo por etapas.
    pub kind: StageFailKind,
    pub limit: TrackLimit,
    /// Percentil 99 del estirado propio de sus fotogramas intermedios (el mayor) y mayor salto
    /// entre dos fotogramas (fracción de D).
    pub strain_p99: f64,
    pub disp_max: f64,
    /// ¿Salió por la variante de caras rígidas (si no, interpolación lineal de nodos)?
    pub by_face: bool,
    /// Unidades de trabajo que gastó el intento físico antes de rendirse.
    pub physical_units: u64,
}

impl ApproxSegment {
    /// ¿Es el PUENTE de un salto entre etapas (ver `bridge`), y no una etapa que no se pudo
    /// calcular? Un puente lleva la causa `Discontinuous` y ningún intento físico propio: la
    /// etapa sí se calculó, lo aproximado es el empalme.
    pub fn is_seam_bridge(&self) -> bool {
        matches!(self.limit, TrackLimit::Discontinuous { .. }) && self.physical_units == 0
    }
}

/// Un hito de la pista por etapas: un estado plano certificado por el que pasa la barra.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackMilestone {
    /// 0 = papel plano; el último es la figura.
    pub index: u32,
    /// Fotograma donde la pista está en este hito, su posición en la barra (`arc`) y su `t`.
    pub frame: u32,
    pub u: f32,
    pub t: f32,
    /// Pliegues plegados en este hito.
    pub folded: u32,
    /// La operación que lleva a este hito desde el anterior (menos plegado): `None` en el papel.
    pub op: Option<OperationKind>,
    /// Pliegues que esa operación pliega y caras del grupo que se mueve (índices del patrón
    /// CONVEXIFICADO; vacío el grupo en el colapso).
    pub creases: Vec<u32>,
    pub faces: Vec<u32>,
}

/// Por qué falló una etapa o el modo por etapas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StageFailKind {
    /// No se pudo encadenar hasta el papel: `creases` son los pliegues sin explicar.
    NoMilestones,
    /// La etapa terminó sin llegar a su hito: `creases` son los que no abrieron.
    Blocked,
    /// Se agotó el presupuesto de trabajo durante la etapa.
    Budget,
    /// Un salto dentro de la etapa supera [`CONTINUITY_MAX`].
    Discontinuous,
    /// No se pudo construir la malla de la etapa.
    BadMesh,
}

/// La etapa que no salió, localizada. Los índices son del patrón CONVEXIFICADO (el de
/// `FinalFigureJob::convex_input`), no del patrón del documento.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageFailure {
    /// Etapa (1 = la primera de la barra, desde el papel) y total de etapas.
    pub stage: u32,
    pub stages: u32,
    pub kind: StageFailKind,
    /// La operación de la etapa (qué se plegaba), si la hay.
    pub op: Option<OperationKind>,
    pub creases: Vec<u32>,
    pub faces: Vec<u32>,
}

/// La pista: malla común, fotogramas por nodo y traspaso por fotograma.
///
/// Los fotogramas van ORDENADOS de t = 0 (papel plano) a t = 1 (figura). Las posiciones son f32
/// en las unidades del patrón.
#[derive(Debug, Clone, PartialEq)]
pub struct FoldTrack {
    pub status: TrackStatus,
    pub metrics: TrackMetrics,
    /// Diagonal del papel (unidad de longitud de las métricas relativas).
    pub diagonal: f64,
    /// Posición de cada nodo en el papel sin plegar (unidades del patrón).
    pub paper: Vec<[f32; 2]>,
    /// Triángulos (índices de nodo), antihorarios en el papel.
    pub triangles: Vec<[u32; 3]>,
    /// Cara (del patrón convexificado) de cada triángulo.
    pub tri_face: Vec<u32>,
    /// `frames.len() / (3·nodes)` fotogramas, fotograma a fotograma, nodo a nodo `x y z`.
    pub frames: Vec<f32>,
    /// `t` físico de cada fotograma (0 plano, 1 figura). Los intermedios de un salto repiten el
    /// de su equilibrio.
    pub fold_t: Vec<f32>,
    /// Longitud de arco ACUMULADA y normalizada (0 a 1): la posición de la barra. Reparte el
    /// tiempo de modo que el movimiento va a velocidad uniforme aunque `t` salte.
    pub arc: Vec<f32>,
    /// Triángulos que se atraviesan por fotograma: `pen_offsets` tiene `frames + 1` entradas
    /// (o ninguna si no se midió) y `pen_tris[pen_offsets[k]..pen_offsets[k+1]]` son los del
    /// fotograma `k`, ordenados.
    pub pen_offsets: Vec<u32>,
    pub pen_tris: Vec<u32>,
}

impl FoldTrack {
    /// Una pista sin malla ni fotogramas.
    pub(crate) fn empty(status: TrackStatus, metrics: TrackMetrics, diagonal: f64) -> FoldTrack {
        FoldTrack {
            status,
            metrics,
            diagonal,
            paper: Vec::new(),
            triangles: Vec::new(),
            tri_face: Vec::new(),
            frames: Vec::new(),
            fold_t: Vec::new(),
            arc: Vec::new(),
            pen_offsets: Vec::new(),
            pen_tris: Vec::new(),
        }
    }

    /// Número de fotogramas.
    pub fn frame_count(&self) -> usize {
        self.fold_t.len()
    }

    /// Nodos de la malla.
    pub fn node_count(&self) -> usize {
        self.paper.len()
    }

    /// Posiciones del fotograma `k`: `3·nodes` valores `x y z`.
    pub fn frame(&self, k: usize) -> &[f32] {
        let n = 3 * self.paper.len();
        &self.frames[k * n..(k + 1) * n]
    }

    /// Triángulos que se atraviesan en el fotograma `k` (vacío si no se midió).
    pub fn penetrating(&self, k: usize) -> &[u32] {
        match (self.pen_offsets.get(k), self.pen_offsets.get(k + 1)) {
            (Some(&a), Some(&b)) => &self.pen_tris[a as usize..b as usize],
            _ => &[],
        }
    }

    /// Fotogramas y peso para la posición de barra `u` ∈ [0, 1] (por longitud de arco):
    /// `(k, k + 1, a)` con posición = `(1 − a)·frame(k) + a·frame(k + 1)`.
    pub fn locate(&self, u: f32) -> Option<(usize, usize, f32)> {
        let n = self.arc.len();
        if n == 0 {
            return None;
        }
        if n == 1 {
            return Some((0, 0, 0.0));
        }
        let u = u.clamp(0.0, 1.0);
        let k = self.arc.partition_point(|&s| s <= u).clamp(1, n - 1);
        let (s0, s1) = (self.arc[k - 1], self.arc[k]);
        let a = if s1 > s0 { ((u - s0) / (s1 - s0)).clamp(0.0, 1.0) } else { 0.0 };
        Some((k - 1, k, a))
    }

    /// Movimiento rígido (rotación 3×3 por filas y traslación) que lleva el fotograma t = 0 al
    /// papel sin plegar en z = 0 (Kabsch, sin reflexión). Es la UNICA conversión entre el
    /// convenio de la pista y el papel del visor (ver la documentación del módulo).
    pub fn rigid_to_paper(&self) -> Option<([[f64; 3]; 3], [f64; 3])> {
        if self.frames.is_empty() {
            return None;
        }
        let n = self.paper.len();
        let f0 = self.frame(0);
        let x: Vec<V3> = (0..n)
            .map(|i| {
                V3::new(f64::from(f0[3 * i]), f64::from(f0[3 * i + 1]), f64::from(f0[3 * i + 2]))
            })
            .collect();
        let y: Vec<V3> =
            self.paper.iter().map(|p| V3::new(f64::from(p[0]), f64::from(p[1]), 0.0)).collect();
        let nf = n as f64;
        let cx = x.iter().fold(V3::zeros(), |a, p| a + p) / nf;
        let cy = y.iter().fold(V3::zeros(), |a, p| a + p) / nf;
        let mut hm = Matrix3::zeros();
        for (p, q) in x.iter().zip(&y) {
            hm += (p - cx) * (q - cy).transpose();
        }
        let svd = hm.svd(true, true);
        let (u, vt) = (svd.u?, svd.v_t?);
        let mut d = Matrix3::identity();
        if (vt.transpose() * u.transpose()).determinant() < 0.0 {
            d[(2, 2)] = -1.0;
        }
        let r = vt.transpose() * d * u.transpose();
        let t = cy - r * cx;
        let rows = [
            [r[(0, 0)], r[(0, 1)], r[(0, 2)]],
            [r[(1, 0)], r[(1, 1)], r[(1, 2)]],
            [r[(2, 0)], r[(2, 1)], r[(2, 2)]],
        ];
        Some((rows, [t.x, t.y, t.z]))
    }
}

/// MEDIDA (tests y diagnóstico): triángulos del fotograma `k` que se atraviesan con Möller
/// estricto, SIN el umbral de la marca de la pista por etapas (`FoldTrack::penetrating`). Lee las
/// posiciones f32 del fotograma: en capas que se tocan puede diferir de la medida en f64.
#[doc(hidden)]
pub fn strict_penetrating(track: &FoldTrack, k: usize) -> Vec<u32> {
    let d = track.diagonal;
    let f = track.frame(k);
    let x: Vec<V3> = (0..track.node_count())
        .map(|i| V3::new(f64::from(f[3 * i]), f64::from(f[3 * i + 1]), f64::from(f[3 * i + 2])) / d)
        .collect();
    let tris: Vec<[usize; 3]> =
        track.triangles.iter().map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect();
    measure::penetrating_triangles(&tris, &x)
}

/// Hilos que conviene repartir en este equipo (1 en la web).
pub fn default_threads() -> usize {
    staged::default_threads()
}

struct Frame {
    t: f64,
    x: Vec<V3>,
    snap: bool,
}

#[derive(Default, Clone)]
struct UnfoldStats {
    solves: u32,
    lm_steps: u64,
    retries: u32,
    unconverged: u32,
    jumps: u32,
}

struct Unfold {
    mesh: Arc<SimMesh>,
    model: Model,
    sky: Skyline,
    /// Unidades por paso de Gauss-Newton (función de la malla).
    step_cost: u64,
    x: Vec<V3>,
    cur: Vec<f64>,
    t: f64,
    dt: f64,
    /// De t = 1 hacia abajo.
    frames: Vec<Frame>,
    relax: Option<(Relax, f64)>,
    stats: UnfoldStats,
    units_at_start: u64,
    /// Solo en una etapa: la guía rígida (pliegue simple) y el estado inicial absoluto.
    guide: Option<stage::Guide>,
    start: Vec<V3>,
    /// Solo en una etapa: el afinado del último equilibrio (al llegar a t = 0).
    polish: Option<(Relax, u32)>,
    /// Solo en una etapa: escalón del ACERCAMIENTO al hito en curso, a qué distancia del hito
    /// (RMS, fracción de D) empezó si se hizo, y los iterados del final de la etapa (afinado y
    /// acercamiento), para los fotogramas.
    approach: Option<usize>,
    approached: Option<f64>,
    ending_path: Vec<Vec<V3>>,
    /// Solo en una etapa: el equilibrio anterior al actual y su `t` (para EXTRAPOLAR el punto de
    /// partida del siguiente); `None` tras un salto.
    prev: Option<(Vec<V3>, f64)>,
}

struct Measuring {
    mesh: Arc<SimMesh>,
    /// Ordenados de t = 0 a t = 1.
    frames: Vec<Frame>,
    stats: UnfoldStats,
    k: usize,
    pen: Vec<Vec<u32>>,
    strain: Vec<f64>,
    /// Triángulos que se atraviesan (estricto, sin umbral) en el último fotograma.
    end_raw: u32,
}

enum Stage {
    Mesh(Box<CreasePattern>, Box<FlatFigure>),
    Unfold(Box<Unfold>),
    Measure(Box<Measuring>),
    /// Modo por etapas: cadena de hitos.
    Milestones(Box<crate::flat_milestones::MilestoneJob>),
    /// Modo por etapas: las etapas entre hitos (malla común y rondas, `staged::Run`).
    Stages,
    Finished,
}

/// La consulta de cancelación que el job mira también DENTRO de sus pasos largos (ver
/// [`FoldTrackJob::with_keep_going`]): `false` = cancelado. La leen los hilos de las etapas, así
/// que es `Send + Sync` (en el escritorio, un `AtomicBool`).
pub type KeepGoing = Arc<dyn Fn() -> bool + Send + Sync>;

/// Generador de la pista, reanudable y con presupuesto.
pub struct FoldTrackJob {
    cap: u64,
    units: u64,
    stage: Stage,
    outcome: Option<FoldTrack>,
    /// Último `t` del desplegado (para el avance).
    fold_t: f64,
    /// El desplegado proyecta un coste inabordable: rendirse al cerrar el paso.
    projection_stop: Option<u64>,
    /// Las capas de la figura, para pasar al modo por etapas (solo con `with_layers`).
    layers: Option<Box<(CreasePattern, FinalFigure)>>,
    params: FoldTrackParams,
    /// El modo por etapas en curso.
    staged: Option<Box<staged::Run>>,
    /// El resultado de una sola etapa (sin pista) que el modo por etapas puede sustituir.
    fallback: Option<FoldTrack>,
    /// Hilos para las etapas del modo por etapas ([`FoldTrackJob::with_threads`]).
    threads: usize,
    /// Interruptor de TEST ([`FoldTrackJob::with_test_fail_stage`]): etapas cuyo resolvedor físico
    /// se anula (la etapa «no llega», sin fusiones).
    force_fail: Vec<usize>,
    /// Interruptor de TEST ([`FoldTrackJob::with_test_seam`]): etapa desplazada y cuánto.
    test_seam: Option<(usize, f64)>,
    /// SOLO medidas: variante única del tramo aproximado.
    test_variant: Option<approx::Variant>,
    /// Interruptores de TEST del rescate con caras rígidas.
    test_rescue: staged::TestRescue,
    /// La cancelación que se consulta dentro de los pasos ([`FoldTrackJob::with_keep_going`]).
    keep_going: Option<KeepGoing>,
    /// Se canceló a mitad: el job ya no avanza y no tiene resultado.
    interrupted: bool,
}

fn empty_track(status: TrackStatus, metrics: TrackMetrics, diagonal: f64) -> FoldTrack {
    FoldTrack::empty(status, metrics, diagonal)
}

impl FoldTrackJob {
    /// Arranca el job. `cp` es el patrón CONVEXIFICADO sobre el que se hizo la figura
    /// (`FinalFigureJob::convex_input`), `figure` la figura certificada.
    ///
    /// SOLO una etapa: sin las capas de la figura no hay hitos que encadenar. Para el modo por
    /// etapas, [`FoldTrackJob::with_layers`].
    pub fn new(cp: &CreasePattern, figure: &FlatFigure, params: FoldTrackParams) -> FoldTrackJob {
        FoldTrackJob {
            cap: params.work_cap.unwrap_or(DEFAULT_WORK_CAP),
            units: 0,
            stage: Stage::Mesh(Box::new(cp.clone()), Box::new(figure.clone())),
            outcome: None,
            fold_t: 1.0,
            projection_stop: None,
            layers: None,
            params,
            staged: None,
            fallback: None,
            threads: staged::default_threads(),
            force_fail: Vec::new(),
            test_seam: None,
            test_variant: None,
            test_rescue: staged::TestRescue::default(),
            keep_going: None,
            interrupted: false,
        }
    }

    /// Con una consulta de cancelación que el job mira también DENTRO de sus pasos largos (cada
    /// paso atómico de las etapas de una ronda y cada fotograma del tramo aproximado), no solo
    /// entre llamadas a [`FoldTrackJob::step`]. En cuanto devuelve `false`, `step` acaba con
    /// [`TrackStep::Done`] SIN resultado ([`FoldTrackJob::interrupted`]). Mientras devuelva `true`
    /// no cambia nada: solo se lee, así que el resultado es el mismo bit a bit.
    ///
    /// MEDIDO (proyecto 5x5 de la comunidad, v0.2.0): un solo paso del tramo aproximado tardó
    /// ~114 s de reloj y, consultando solo entre pasos, «Cancelar» no lo paraba.
    pub fn with_keep_going(mut self, keep_going: KeepGoing) -> FoldTrackJob {
        self.keep_going = Some(keep_going);
        self
    }

    /// ¿Se canceló a mitad (con [`FoldTrackJob::with_keep_going`])? Entonces no hay resultado.
    pub fn interrupted(&self) -> bool {
        self.interrupted
    }

    /// ¿Sigue? (sin consulta de cancelación, siempre).
    fn go(&self) -> bool {
        self.keep_going.as_ref().is_none_or(|f| f())
    }

    /// Como [`FoldTrackJob::new`] con la figura certificada COMPLETA (sus capas): si una sola
    /// etapa se bloquea o cuesta demasiado y `params.staged`, la pista se rehace por etapas entre
    /// estados planos intermedios (ver [`crate::flat_milestones`]).
    pub fn with_layers(
        cp: &CreasePattern,
        figure: &FinalFigure,
        params: FoldTrackParams,
    ) -> FoldTrackJob {
        let mut job = FoldTrackJob::new(cp, &figure.figure, params);
        if params.staged != StageMode::Off {
            job.layers = Some(Box::new((cp.clone(), figure.clone())));
        }
        if params.staged == StageMode::Always {
            job.begin_staged();
        }
        job
    }

    /// La etapa que se está CALCULANDO y el total, en el orden de cálculo (1 = la primera, la que
    /// acaba en la figura), si el job va por etapas y ya conoce la cadena de hitos. Ojo: las
    /// etapas de `metrics.failure` y los hitos van en el orden de la BARRA (desde el papel).
    pub fn stage_progress(&self) -> Option<(u32, u32)> {
        self.staged.as_ref().and_then(|s| s.progress())
    }

    /// La fase en curso (`None` si ya terminó).
    pub fn phase(&self) -> Option<TrackPhase> {
        match self.stage {
            Stage::Milestones(_) => Some(TrackPhase::Milestones),
            Stage::Stages => Some(TrackPhase::Stage),
            Stage::Mesh(..) => Some(TrackPhase::Mesh),
            Stage::Unfold(_) => Some(TrackPhase::Unfold),
            Stage::Measure(_) => Some(TrackPhase::Measure),
            Stage::Finished => None,
        }
    }

    /// Unidades de trabajo gastadas en total.
    pub fn units_done(&self) -> u64 {
        self.units
    }

    /// Tope de trabajo de este job.
    pub fn work_cap(&self) -> u64 {
        self.cap
    }

    fn running(&self) -> TrackStep {
        match self.phase() {
            Some(phase) if self.outcome.is_none() => {
                TrackStep::Running { phase, units_done: self.units, fold_t: self.fold_t }
            }
            _ => TrackStep::Done,
        }
    }

    fn metrics_base(&self) -> TrackMetrics {
        let extra = self.staged.as_ref().map(|s| s.extra()).unwrap_or_default();
        TrackMetrics { work_units: self.units, work_cap: self.cap, ..extra }
    }

    fn finish(&mut self, track: FoldTrack) {
        self.stage = Stage::Finished;
        self.outcome = Some(track);
    }

    /// Avanza hasta `max_units` unidades (mínimo 1 paso atómico). Con el mismo patrón y la misma
    /// figura el resultado es el mismo para cualquier troceo.
    pub fn step(&mut self, max_units: u64) -> TrackStep {
        let mut budget = max_units.max(1);
        loop {
            if self.outcome.is_some() {
                return TrackStep::Done;
            }
            if self.interrupted || !self.go() {
                self.interrupted = true;
                return TrackStep::Done;
            }
            let cost = self.advance();
            self.units += cost;
            if !self.go() {
                // cancelado a mitad del paso: lo que dejó a medias no se remata
                self.interrupted = true;
                return TrackStep::Done;
            }
            budget = budget.saturating_sub(cost);
            if self.outcome.is_some() {
                return TrackStep::Done;
            }
            if let Some(projected) = self.projection_stop.take() {
                self.give_up(Some(projected));
                if self.outcome.is_some() {
                    return TrackStep::Done;
                }
            }
            if self.units > self.cap
                && self.staged.as_ref().is_some_and(|r| !r.over_cap)
                && !matches!(self.stage, Stage::Measure(_))
                && self.give_up_staged()
            {
                return TrackStep::Done;
            }
            if self.units > self.cap
                && self.staged.is_none()
                && matches!(self.stage, Stage::Unfold(_))
            {
                self.give_up(None);
                if self.outcome.is_some() {
                    return TrackStep::Done;
                }
            }
            if budget == 0 {
                return self.running();
            }
        }
    }

    /// El resultado, si ya terminó.
    pub fn outcome(&self) -> Option<&FoldTrack> {
        self.outcome.as_ref()
    }

    /// Consume el job y da el resultado (`None` si no terminó).
    pub fn into_outcome(self) -> Option<FoldTrack> {
        self.outcome
    }

    /// Un paso atómico. Devuelve su coste en unidades.
    fn advance(&mut self) -> u64 {
        match std::mem::replace(&mut self.stage, Stage::Finished) {
            Stage::Mesh(cp, fig) => {
                let cost = 1 + fig.triangles.len() as u64 / 1000;
                match build_mesh(&cp, &fig, LayerParams::default().rel_tolerance) {
                    Ok(mesh) => self.begin_unfold(mesh),
                    Err(p) => {
                        let reason = TrackLimit::BadMesh(p.into());
                        let m = self.metrics_base();
                        self.finish(empty_track(TrackStatus::Unavailable { reason }, m, 0.0));
                    }
                }
                cost
            }
            Stage::Unfold(u) => self.advance_unfold(u),
            Stage::Measure(m) => self.advance_measure(m),
            Stage::Milestones(mj) => self.advance_milestones(mj),
            Stage::Stages => self.advance_stages(),
            Stage::Finished => 0,
        }
    }

    fn begin_unfold(&mut self, mesh: SimMesh) {
        let mesh = Arc::new(mesh);
        let model = Model::new(Arc::clone(&mesh), Params::default());
        let sky = Skyline::new(mesh.paper.len(), &model.adjacency());
        let step_cost = 1 + sky.flops() / UNIT_FLOPS;
        let x = mesh.fig.clone();
        let cur: Vec<f64> = mesh
            .hinges
            .iter()
            .map(|h| match math::dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]) {
                Some((t, _)) => math::unwrap(t, h.theta_fig),
                None => h.theta_fig,
            })
            .collect();
        let frames = vec![Frame { t: 1.0, x: x.clone(), snap: false }];
        let dt = model.p.dt0;
        self.stage = Stage::Unfold(Box::new(Unfold {
            mesh,
            model,
            sky,
            step_cost,
            x,
            cur,
            t: 1.0,
            dt,
            frames,
            relax: None,
            stats: UnfoldStats::default(),
            units_at_start: self.units,
            guide: None,
            start: Vec::new(),
            polish: None,
            approach: None,
            approached: None,
            ending_path: Vec::new(),
            prev: None,
        }));
    }

    /// Termina con el resultado de UNA etapa sin pista: si se puede, pasa al modo por etapas y
    /// guarda este resultado como el de respaldo.
    fn finish_single_failure(&mut self, track: FoldTrack) {
        if self.try_begin_staged(&track) {
            self.fallback = Some(track);
        } else {
            self.finish(track);
        }
    }

    /// Se rinde con lo que haya: parcial si ya cubre hasta `PARTIAL_MAX_T`, si no no disponible.
    fn give_up(&mut self, projected: Option<u64>) {
        let stage = std::mem::replace(&mut self.stage, Stage::Finished);
        let Stage::Unfold(u) = stage else {
            // fuera del desplegado (malla o medida) el tope no debería saltar; si salta, no hay
            // pista
            let m = self.metrics_base();
            self.finish(empty_track(
                TrackStatus::Unavailable { reason: TrackLimit::BudgetExhausted { t_reached: 1.0 } },
                m,
                0.0,
            ));
            return;
        };
        let t_reached = u.t as f32;
        let reason = match projected {
            Some(projected_units) => TrackLimit::TooExpensive { t_reached, projected_units },
            None => TrackLimit::BudgetExhausted { t_reached },
        };
        let mut metrics = self.metrics_base();
        metrics.t_reached = t_reached;
        fill_stats(&mut metrics, &u.mesh, &u.stats);
        if f64::from(t_reached) <= PARTIAL_MAX_T {
            let mut frames = u.frames;
            frames.reverse();
            let track =
                assemble(&u.mesh, frames, None, metrics, |_| TrackStatus::Partial { reason });
            self.finish_single_failure(track);
        } else {
            let track = empty_track(TrackStatus::Unavailable { reason }, metrics, u.mesh.d);
            self.finish_single_failure(track);
        }
    }

    /// Un paso del desplegado de UNA etapa (la pista por etapas tiene el suyo: `staged`).
    fn advance_unfold(&mut self, mut u: Box<Unfold>) -> u64 {
        let mut cost = u.step_cost;
        match u.relax.take() {
            None => {
                // próximo equilibrio: t baja `dt`
                let tn = if u.t <= u.dt + 1e-12 { 0.0 } else { u.t - u.dt };
                let relax = Relax::start(&u.model, u.x.clone(), u.cur.clone(), tn);
                u.relax = Some((relax, tn));
                cost = 1;
            }
            Some((mut relax, tn)) => {
                relax.step(&u.model, &mut u.sky);
                u.stats.lm_steps += 1;
                if relax.finished(&u.model) {
                    conclude_solve(&mut u, relax, tn);
                } else {
                    u.relax = Some((relax, tn));
                }
            }
        }
        self.fold_t = u.t;
        if u.t <= 1e-12 {
            self.finish_unfold(u);
            return cost;
        }
        // proyección: pasado el octavo del presupuesto, ¿saldría a cuenta seguir?
        let now = self.units + cost;
        let progress = 1.0 - u.t;
        if now > self.cap / 8 && progress > 1e-3 {
            let projected = now.saturating_sub(u.units_at_start) as f64 / progress;
            if projected > PROJECTION_FACTOR * self.cap as f64 {
                self.projection_stop = Some(projected as u64);
            }
        }
        self.stage = Stage::Unfold(u);
        cost
    }

    /// El desplegado llegó a t = 0: comprobaciones baratas y paso a la medida por fotograma.
    fn finish_unfold(&mut self, u: Box<Unfold>) {
        let Unfold { mesh, mut frames, stats, .. } = *u;
        frames.reverse();
        let mut metrics = self.metrics_base();
        metrics.t_reached = 0.0;
        fill_stats(&mut metrics, &mesh, &stats);
        let flat: Vec<V3> = mesh.paper.iter().map(|p| V3::new(p.x, p.y, 0.0)).collect();
        let rms = measure::rms_aligned(&frames[0].x, &flat);
        metrics.rms_flat = rms;
        if rms.is_nan() || rms > FLAT_RMS_MAX {
            let stuck: Vec<u32> = measure::crease_angles(&mesh, &frames[0].x)
                .into_iter()
                .filter(|&(_, th)| th >= OPEN_ANGLE)
                .map(|(c, _)| c as u32)
                .collect();
            let reason = TrackLimit::Blocked { rms_to_plane: rms, stuck_creases: stuck };
            let track = empty_track(TrackStatus::Unavailable { reason }, metrics, mesh.d);
            self.finish_single_failure(track);
            return;
        }
        let mut disp_max = 0.0f64;
        for k in 1..frames.len() {
            disp_max = disp_max.max(measure::max_displacement(&frames[k].x, &frames[k - 1].x));
        }
        if disp_max > CONTINUITY_MAX {
            metrics.disp_max = disp_max;
            let reason = TrackLimit::Discontinuous { disp_max };
            let track = empty_track(TrackStatus::Unavailable { reason }, metrics, mesh.d);
            self.finish_single_failure(track);
            return;
        }
        self.stage = Stage::Measure(Box::new(Measuring {
            mesh,
            frames,
            stats,
            k: 0,
            pen: Vec::new(),
            strain: Vec::new(),
            end_raw: 0,
        }));
    }

    /// Mide un LOTE de [`MEASURE_BATCH`] fotogramas: los pares que se atraviesan y el estirado de
    /// cada uno (en paralelo en nativo: cada fotograma es independiente). El lote es fijo: el
    /// resultado no depende de los hilos ni del troceo. (La pista por etapas mide cada etapa en
    /// su propio trabajo: ver `staged`.)
    fn advance_measure(&mut self, mut m_box: Box<Measuring>) -> u64 {
        let per_frame = 1 + m_box.mesh.tris.len() as u64 / 200;
        let m = &mut *m_box;
        let k0 = m.k;
        let k1 = (k0 + MEASURE_BATCH).min(m.frames.len());
        let measured = measure_frames(&m.mesh, &m.frames[k0..k1], self.threads);
        for (k, (pairs, strain)) in (k0..k1).zip(measured) {
            if k + 1 == m.frames.len() {
                m.end_raw = measure::triangles_of(&pairs).len() as u32;
            }
            m.pen.push(measure::triangles_of(&pairs));
            m.strain.push(strain);
        }
        m.k = k1;
        let cost = per_frame * (k1 - k0) as u64;
        if m.k < m.frames.len() {
            self.stage = Stage::Measure(m_box);
            return cost;
        }
        let Measuring { mesh, frames, stats, pen, strain, end_raw, .. } = *m_box;
        self.finish_measured(&mesh, frames, &stats, pen, &strain, end_raw, cost);
        cost
    }

    /// La pista medida (traspaso `pen` y estirado `strain` por fotograma, `end_raw` pares estrictos
    /// en el último): métricas, ensamblado y veredicto. `cost` es el del paso en curso.
    #[allow(clippy::too_many_arguments)]
    fn finish_measured(
        &mut self,
        mesh: &SimMesh,
        frames: Vec<Frame>,
        stats: &UnfoldStats,
        pen: Vec<Vec<u32>>,
        strain: &[f64],
        end_raw: u32,
        cost: u64,
    ) {
        let mut metrics = self.metrics_base();
        metrics.work_units = self.units + cost;
        fill_stats(&mut metrics, mesh, stats);
        let flat: Vec<V3> = mesh.paper.iter().map(|p| V3::new(p.x, p.y, 0.0)).collect();
        metrics.rms_flat = measure::rms_aligned(&frames[0].x, &flat);
        let last = frames.len() - 1;
        // el estado final no admite traspaso ninguno: se cuenta el estricto, sin umbral
        metrics.pen_end = end_raw;
        for (k, s) in strain.iter().enumerate().take(last) {
            if *s > metrics.strain_p99_max {
                metrics.strain_p99_max = *s;
                metrics.strain_p99_max_t = frames[k].t as f32;
            }
        }
        let track = assemble(mesh, frames, Some(pen), metrics, |m| {
            if m.pen_end > 0 {
                TrackStatus::Unavailable {
                    reason: TrackLimit::FigurePenetrates { pairs: m.pen_end },
                }
            } else {
                TrackStatus::Complete
            }
        });
        self.finish(track);
    }
}

/// Fotogramas por paso de la medida (traspaso y estirado).
const MEASURE_BATCH: usize = 32;

/// Pares que se atraviesan y percentil 99 del estirado de cada fotograma de `frames`, en orden;
/// repartidos entre `threads` hilos en nativo.
fn measure_frames(
    mesh: &SimMesh,
    frames: &[Frame],
    threads: usize,
) -> Vec<(Vec<(usize, usize)>, f64)> {
    let one = |f: &Frame| {
        (measure::penetrating_pairs(&mesh.tris, &f.x), measure::strain_p99(mesh, &f.x, 1e-3))
    };
    #[cfg(not(target_arch = "wasm32"))]
    if threads > 1 && frames.len() > 1 {
        let per = frames.len().div_ceil(threads);
        return std::thread::scope(|s| {
            let handles: Vec<_> = frames
                .chunks(per)
                .map(|c| s.spawn(move || c.iter().map(one).collect::<Vec<_>>()))
                .collect();
            handles.into_iter().flat_map(|h| h.join().expect("hilo de la medida")).collect()
        });
    }
    let _ = threads;
    frames.iter().map(one).collect()
}

fn fill_stats(metrics: &mut TrackMetrics, mesh: &SimMesh, stats: &UnfoldStats) {
    metrics.nodes = mesh.paper.len() as u32;
    metrics.triangles = mesh.tris.len() as u32;
    metrics.nonmanifold_edges = mesh.nonmanifold_edges as u32;
    metrics.solves = stats.solves;
    metrics.lm_steps = stats.lm_steps;
    metrics.retries = stats.retries;
    metrics.unconverged = stats.unconverged;
    metrics.jumps = stats.jumps;
}

/// Cierra una relajación: acepta el equilibrio, reintenta con menos paso o rellena un salto.
fn conclude_solve(u: &mut Unfold, relax: Relax, tn: f64) {
    let (dmax, dtmin, dt0) = (u.model.p.dmax, u.model.p.dtmin, u.model.p.dt0);
    u.stats.solves += 1;
    let disp = measure::max_displacement(&relax.x, &u.x);
    if disp > dmax && u.dt > dtmin * 1.0001 {
        u.dt *= 0.5;
        u.stats.retries += 1;
        return;
    }
    if relax.gmax > 1e-6 {
        u.stats.unconverged += 1;
    }
    if disp > dmax {
        // SALTO: el equilibrio no es continuo en t. Los iterados de la relajación son un
        // camino continuo: se insertan como fotogramas intermedios.
        let mut last = u.x.clone();
        for r in &relax.path {
            if measure::max_displacement(r, &last) >= 0.5 * dmax {
                u.frames.push(Frame { t: tn, x: r.clone(), snap: true });
                last = r.clone();
            }
        }
        u.stats.jumps += 1;
    }
    u.x = relax.x;
    u.cur = relax.cur;
    u.t = tn;
    u.frames.push(Frame { t: tn, x: u.x.clone(), snap: false });
    if disp < 0.35 * dmax {
        u.dt = (u.dt * 2.0).min(dt0);
    }
}

/// Empaqueta los fotogramas (ORDENADOS de t = 0 a t = 1) en un [`FoldTrack`]: f32, arco, traspaso.
fn assemble(
    mesh: &SimMesh,
    frames: Vec<Frame>,
    pen: Option<Vec<Vec<u32>>>,
    mut metrics: TrackMetrics,
    status: impl FnOnce(&TrackMetrics) -> TrackStatus,
) -> FoldTrack {
    let d = mesh.d;
    metrics.frames = frames.len() as u32;
    metrics.snap_frames = frames.iter().filter(|f| f.snap).count() as u32;
    // desplazamiento y arco
    let mut arc = vec![0.0f64; frames.len()];
    for k in 1..frames.len() {
        let dk = measure::max_displacement(&frames[k].x, &frames[k - 1].x);
        arc[k] = arc[k - 1] + dk;
        if dk > metrics.disp_max {
            metrics.disp_max = dk;
            metrics.disp_max_t = frames[k].t as f32;
        }
    }
    let total = arc.last().copied().unwrap_or(0.0);
    let arc: Vec<f32> = if total > 0.0 {
        arc.iter().map(|s| (s / total) as f32).collect()
    } else {
        let n = frames.len().max(2) as f32 - 1.0;
        (0..frames.len()).map(|k| k as f32 / n).collect()
    };
    for m in metrics.milestones.iter_mut() {
        let k = (m.frame as usize).min(frames.len() - 1);
        m.u = arc[k];
        m.t = frames[k].t as f32;
    }
    let mut pen_offsets = Vec::new();
    let mut pen_tris = Vec::new();
    if let Some(pen) = &pen {
        metrics.pen_measured = true;
        pen_offsets.push(0u32);
        for (k, p) in pen.iter().enumerate() {
            pen_tris.extend_from_slice(p);
            pen_offsets.push(pen_tris.len() as u32);
            if !p.is_empty() {
                metrics.pen_frames += 1;
            }
            if p.len() as u32 > metrics.pen_peak {
                metrics.pen_peak = p.len() as u32;
                metrics.pen_peak_t = frames[k].t as f32;
            }
        }
    }
    let status = status(&metrics);
    let mut flat: Vec<f32> = Vec::with_capacity(frames.len() * mesh.paper.len() * 3);
    for f in &frames {
        for p in &f.x {
            flat.extend([(p.x * d) as f32, (p.y * d) as f32, (p.z * d) as f32]);
        }
    }
    FoldTrack {
        status,
        metrics,
        diagonal: d,
        paper: mesh.paper.iter().map(|p| [(p.x * d) as f32, (p.y * d) as f32]).collect(),
        triangles: mesh.tris.iter().map(|t| [t[0] as u32, t[1] as u32, t[2] as u32]).collect(),
        tri_face: mesh.tri_face.iter().map(|&f| f as u32).collect(),
        frames: flat,
        fold_t: frames.iter().map(|f| f.t as f32).collect(),
        arc,
        pen_offsets,
        pen_tris,
    }
}
