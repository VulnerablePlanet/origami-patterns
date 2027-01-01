//! Protocolo ventana <-> worker de la figura final (cambio `estado-plano-con-capas`, F3-W1).
//!
//! La figura final (`engine::flat_figure::FinalFigureJob`) puede costar cientos de milisegundos
//! y, en patrones grandes, segundos: no se calcula en el hilo de la ventana. En la web corre en un
//! Web Worker (segundo binario wasm solo del motor) y en nativo en un hilo del pool de tareas.
//! Esta crate es lo COMPARTIDO por los dos mundos:
//!
//! * los mensajes ([`FigureRequest`], [`WorkerMsg`], [`FigureReport`]) y su cable binario
//!   ([`encode`] / [`decode`]);
//! * [`run_job`], el UNICO bucle que ejecuta el job (el mismo codigo en el worker y en el hilo
//!   nativo: mismo resultado por construccion);
//! * [`fingerprint`], la huella FNV de una malla (la de las huellas doradas del motor).
//!
//! # El cable es BINARIO y los `f64` viajan como BITS
//!
//! PROHIBIDO `serde_json` con floats entre la ventana y el worker, y PROHIBIDO activar
//! `serde_json/float_roundtrip` en el grafo del workspace. Medido (#2394): el JSON por defecto no
//! es exacto (94 112 de 1e6 floats aleatorios cambian; el CP del waterbomb 5 cambia 36 de 282 y
//! su huella pasa a `0x950af60fada17f9e`), y `float_roundtrip`, una vez activado, cambia el
//! import FOLD (la huella de Bookman pasa a `0xd029fe2f60f493e1`). El cable usa `postcard`: f64
//! como 8 bytes little-endian (los bits, con `-0.0`, subnormales y payload de NaN), enteros
//! varint. Esta crate es la UNICA que depende de `postcard`. Los tests de `tests/` lo vigilan con
//! las huellas doradas.
//!
//! # Culpables en coordenadas de PAPEL
//!
//! Cuando no hay figura, el informe lleva los culpables ya resueltos a geometria del papel
//! (vertices, creases y caras del patron), de modo que la interfaz los pinta sin mapear indices.
//! Los indices de cara de los resultados del motor son los del patron CONVEXIFICADO (trampa
//! #2387); aqui se resuelven contra el, no contra el patron original.
//!
//! # Numeracion CANONICA
//!
//! El trabajo (figura y pista) se hace sobre el patron renumerado por GEOMETRIA (`canon`): el
//! resultado es el mismo con cualquier numeracion de la entrada. Todo indice de vertice, pliegue o
//! cara que sale (culpables, triangulos y volteos de la figura, `tri_face`, hitos, etapa fallida,
//! pliegues atascados) se TRADUCE de vuelta al patron convexificado de la entrada: los pliegues
//! del documento conservan su indice y las diagonales van al final.

mod assign;
mod build;
mod canon;
mod run;
mod serve;
pub mod sides;
mod track;
mod wire;

use engine::cp::CreasePattern;
use serde::{Deserialize, Serialize};

pub use assign::{
    run_assign, AssignReport, AssignRequest, AssignRun, AssignStage, AssignStep, AssignVerdict,
    AssignedMv, StructuralInfo, ASSIGN_MAGIC,
};
pub use build::{run_build, BuildKind, BuildOutcome, BuildReason, BuildWireRequest, BUILD_MAGIC};
pub use run::{
    run_job, run_job_and_fold, run_job_and_track, run_job_and_track_cancellable,
    run_job_and_track_staged, RunProgress, TrackOutcome, CHUNK, REFINE_MAX_FACES, TRACK_CHUNK,
};
pub use serve::{serve_request, PROGRESS_MIN_MS};
pub use track::{
    preview_messages, track_messages, TrackAssembler, TrackChunk, TrackHeader, TRACK_CHUNK_FLOATS,
};
pub use wire::{decode, encode, fingerprint, WireError};

/// Version del cable. Se sube con CUALQUIER cambio de los mensajes: el worker publica
/// `Ready { protocol }` al arrancar y la ventana lo compara (un worker en cache con otro
/// protocolo hablaria otro idioma).
///
/// 3: pista por etapas. `FoldTrackParams` lleva `staged` y `staged_cap`, `TrackMetrics` los hitos
/// y la etapa que fallo, y `WorkerMsg::TrackStage` (al final) avisa de la etapa en calculo.
///
/// 4: tramo aproximado. `TrackMetrics` lleva `approximate`, la lista de tramos que el resolvedor
/// fisico no consiguio y se muestran como un movimiento geometrico entre sus dos hitos
/// (`ApproxSegment`); una pista con tramos aproximados es `Complete`.
///
/// 5: culpables por causa. `CulpritCause` gana `OddDegree`, `Maekawa` y `Kawasaki` (al final): el
/// fallo local de un vertice se reparte por lo que hay que corregir, y los culpables salen
/// ORDENADOS por gravedad (los locales delante de las caras de un conflicto de capas).
///
/// 6: calculo de montes y valles. `AssignRequest` (empieza por [`ASSIGN_MAGIC`]) y
/// `WorkerMsg::Assigned` (al final), con el progreso por los `Progress` de siempre.
///
/// 7: calculo de montes y valles guiado por roles. `AssignRequest` gana `roles` y
/// `promote_references` (al final); `AssignedMv` gana `structural`; `AssignVerdict` gana
/// `LocallyUnsat` y `TooExpensive` la etapa donde se agoto el tope; `PhaseTag` gana `Tables`,
/// `Encode`, `Sat` y `Global` (al final). Con `roles: None` el calculo y su informe son los de 6.
///
/// 8: «Construir 3D» en el worker. `BuildWireRequest` (empieza por [`BUILD_MAGIC`]) y
/// `WorkerMsg::Built` (al final) llevan la sesion de fisica ya montada; `CulpritCause` gana
/// `BorderFan` y `BorderStrip` (al final). El cable de la sesion (`PhysicsSession` y sus piezas)
/// es nuevo. Subirlo recalcula UNA vez las pistas guardadas (el protocolo va en el nombre del
/// archivo de la cache).
///
/// 9: pista rapida. `FoldTrackParams` y `TrackMetrics` ganan `quick` (al final) y
/// `WorkerMsg::TrackPreview` (al final) entrega una pista que ya se puede recorrer mientras la
/// fisica calcula la definitiva.
///
/// 10: `CulpritCause` gana `Curve` (al final): los puntos de un pliegue curvo.
pub const PROTOCOL: u32 = 11;

/// Peticion de una figura.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FigureRequest {
    pub protocol: u32,
    /// Identificador del trabajo: los resultados de un `job` viejo se descartan.
    pub job: u64,
    pub cp: CreasePattern,
    /// Tope de propagaciones por componente. `None` = el de por defecto del motor.
    pub work_cap: Option<u64>,
    /// Altura de un escalon. `None` = el grosor de la fisica (`paper_thickness`).
    pub thickness: Option<f64>,
}

impl PartialEq for FigureRequest {
    /// Igualdad BIT A BIT (`-0.0 != 0.0`, un NaN es igual a si mismo si tiene los mismos bits):
    /// es la que importa para un cable exacto.
    fn eq(&self, other: &Self) -> bool {
        self.protocol == other.protocol
            && self.job == other.job
            && self.work_cap == other.work_cap
            && self.thickness.map(f64::to_bits) == other.thickness.map(f64::to_bits)
            && cp_bits_eq(&self.cp, &other.cp)
    }
}

/// Peticion de una figura Y su pista de plegado. Es una `FigureRequest` seguida de los parametros
/// de la pista: el worker calcula la figura (publica `Done` como siempre) y, si sale una figura
/// certificada, la pista (`TrackProgress`, `TrackHeader`, `TrackChunk`.., `TrackDone`).
///
/// Cable: los bytes de una `TrackRequest` son los de su `FigureRequest` mas los parametros, asi que
/// `serve_request` distingue una de otra porque una `FigureRequest` decodificada estricta no
/// admite bytes sobrantes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackRequest {
    pub figure: FigureRequest,
    pub track: engine::fold_track::FoldTrackParams,
}

fn cp_bits_eq(a: &CreasePattern, b: &CreasePattern) -> bool {
    a.vertices.len() == b.vertices.len()
        && a.creases.len() == b.creases.len()
        && a.faces.len() == b.faces.len()
        && a.vertices.iter().zip(&b.vertices).all(|(p, q)| {
            p.position.x.to_bits() == q.position.x.to_bits()
                && p.position.y.to_bits() == q.position.y.to_bits()
                && p.is_boundary == q.is_boundary
        })
        && a.creases.iter().zip(&b.creases).all(|(c, d)| {
            c.v0 == d.v0
                && c.v1 == d.v1
                && c.assignment == d.assignment
                && c.target_fold_angle.to_bits() == d.target_fold_angle.to_bits()
        })
        && a.faces.iter().zip(&b.faces).all(|(f, g)| f.vertices == g.vertices)
}

/// Fase del trabajo, en orden. Es la `FinalPhase` del motor sin sus tipos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PhaseTag {
    Overlay,
    Problem,
    Seed,
    InitialAssignment,
    Components,
    Search,
    Figure,
    Verify,
    /// Calculo por roles: tablas locales de cada vertice.
    Tables,
    /// Calculo por roles: codificacion SAT.
    Encode,
    /// Calculo por roles: busqueda SAT.
    Sat,
    /// Calculo por roles: capas globales.
    Global,
}

/// Lo que el worker publica hacia la ventana.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum WorkerMsg {
    /// El worker esta listo (los mensajes enviados antes de que registre su `onmessage` se
    /// pierden: la ventana encola hasta recibir esto).
    Ready { protocol: u32 },
    /// Avance: la fase en curso y las unidades gastadas (monotono).
    Progress { job: u64, phase: PhaseTag, units: u64 },
    /// El trabajo termino (con figura o con la causa por la que no la hay).
    Done { job: u64, report: FigureReport },
    /// El worker murio (panico) o no entendio la peticion.
    Crashed { job: Option<u64>, message: String },
    /// Avance de la pista: fase, unidades de trabajo (monotono) y `t` por el que va el
    /// desplegado (1 al empezar, 0 al acabar). Solo tras el `Done` de la figura.
    TrackProgress { job: u64, phase: engine::fold_track::TrackPhase, units: u64, fold_t: f32 },
    /// La malla de la pista (siempre, aunque no haya fotogramas).
    TrackHeader { job: u64, header: Box<TrackHeader> },
    /// Fotogramas consecutivos de la pista.
    TrackChunk { job: u64, chunk: Box<TrackChunk> },
    /// La pista termino: veredicto y metricas. Es el ultimo mensaje del trabajo.
    TrackDone {
        job: u64,
        status: engine::fold_track::TrackStatus,
        metrics: Box<engine::fold_track::TrackMetrics>,
    },
    /// La pista por etapas empieza a calcular la etapa `stage` de `stages` (1 = la primera que
    /// se calcula, la que acaba en la figura; el orden de CALCULO, no el de la barra). Solo
    /// con pista por etapas, tras el `Done` de la figura.
    TrackStage { job: u64, stage: u32, stages: u32 },
    /// El calculo de montes y valles termino. Es el ultimo mensaje de una `AssignRequest`.
    Assigned { job: u64, report: AssignReport },
    /// El «Construir 3D» termino. Es el ultimo (y unico) mensaje de una `BuildWireRequest`.
    Built { job: u64, outcome: Box<BuildOutcome> },
    /// Cierra una pista PROVISIONAL (tras su cabecera y sus trozos): ya va del papel a la figura y
    /// se puede recorrer, pero la fisica sigue y mandara la definitiva con su `TrackDone`.
    TrackPreview { job: u64, metrics: Box<engine::fold_track::TrackMetrics> },
}

/// Informe de un trabajo terminado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FigureReport {
    pub job: u64,
    /// Unidades de trabajo gastadas en total.
    pub units: u64,
    pub verdict: FigureVerdict,
}

/// El veredicto. SOLO `Figure` lleva malla (invariante I8: sin figura certificada no hay malla).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FigureVerdict {
    Figure(Box<FigureMesh>),
    /// Lo unico que impide plegarlo plano son sus pliegues curvos, y no es un error: no hay figura
    /// plana, y la pista que sigue cierra los pliegues hasta donde da el papel.
    Curved,
    /// El papel no tiene estado plano: los culpables lo localizan.
    NotFlat {
        culprits: Vec<Culprit>,
    },
    /// Ninguna asignacion de capas cumple las restricciones.
    Unsatisfiable {
        culprits: Vec<Culprit>,
        constraint: String,
    },
    /// El tope de trabajo se agoto (determinista: cuenta propagaciones, no tiempo).
    TooHard {
        component: u32,
        size: u32,
        explored: u64,
        found: u32,
    },
    /// Un pellizco hace que la figura se atraviese.
    Pinch {
        culprits: Vec<Culprit>,
    },
    /// Un fallo sin variante propia.
    Failed {
        message: String,
    },
}

/// La malla de la figura, en f64 EXACTOS (la ventana baja a f32 solo para pintar).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FigureMesh {
    /// Un escalon de altura.
    pub thickness: f64,
    /// Puntos `(x, y)` del estado plano plegado.
    pub points: Vec<[f64; 2]>,
    /// `(punto, k)`: la altura de un nodo es `z = k * thickness`.
    pub nodes: Vec<[u32; 2]>,
    /// `(cara, n0, n1, n2)`: tres nodos antihorarios en el plano.
    pub triangles: Vec<[u32; 4]>,
    /// Volteo de cada cara del patron convexificado (los `cara` de `triangles`): boca abajo en
    /// el estado plano. Sirve para pintar anverso y reverso.
    pub face_flipped: Vec<bool>,
    /// Avisos que no impiden la figura.
    pub notes: Vec<String>,
    pub stats: MeshStats,
    /// Estirado maximo de barra frente al reposo de la fisica (fraccion; `None` si no se pudo
    /// medir). Dato del aviso ambar (`DISTORTION_WARNING` = 0.02).
    pub bar_strain: Option<f64>,
}

/// Cifras de la construccion de la malla.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MeshStats {
    pub points: u64,
    pub cells: u64,
    pub nodes: u64,
    pub triangles: u64,
    pub steiner: u64,
    pub pinch_points: u64,
    pub merged_nodes: u64,
    pub max_faces_at_point: u32,
    pub max_stack: u32,
    pub max_k: u32,
    pub max_vertex_k: u32,
    pub vertex_points_added: u64,
    pub empty_cells: u64,
    pub max_vertex_offset: f64,
    pub overlay_eps: f64,
}

/// Por que un elemento del papel es culpable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CulpritCause {
    /// Patron mal formado (indices fuera de rango, posiciones no finitas, arista sin crease).
    Malformed,
    DegenerateCrease,
    /// El desarrollo no cierra alrededor de un vertice.
    Holonomy,
    /// El vertice no es plano-plegable por si solo (Maekawa / Kawasaki / BLB).
    LocalFlatFold,
    /// Un lazo que no cierra (cortes, agujeros).
    CycleMismatch,
    /// El papel toca consigo mismo en un vertice sin crease que lo una.
    NotIsometric,
    NonConvexFace,
    DisconnectedPaper,
    /// Cara implicada en una restriccion de capas que ninguna asignacion cumple.
    UnsatisfiableFace,
    /// Cara implicada en un pellizco.
    PinchFace,
    /// Vertice con un numero impar de pliegues: ninguna asignacion lo pliega plano.
    OddDegree,
    /// Vertice con las montanas y los valles descompensados (su diferencia no es 2): se arregla
    /// invirtiendo pliegues.
    Maekawa,
    /// Vertice cuyos angulos no cumplen Kawasaki: ninguna asignacion lo arregla, hay que mover,
    /// anadir o quitar un pliegue.
    Kawasaki,
    /// Vertice del BORDE cuyos pliegues no se pueden aplanar (abanico roto). Solo se acusa cuando
    /// no hay figura; no vota en el veredicto (ADR-0009: avisa, no veta).
    BorderFan,
    /// Tira rota del borde: dos pliegues perpendiculares seguidos en el mismo lado, con la misma
    /// M/V y un tramo entre ellos mas corto que sus dos vecinos.
    BorderStrip,
    /// Punto de un pliegue curvo: ahi el papel se curva, no se aplana. No es un error del dibujo.
    Curve,
}

/// Un culpable: la causa, un texto para la persona y su geometria en el PAPEL.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Culprit {
    pub cause: CulpritCause,
    pub text: String,
    pub geom: CulpritGeom,
}

/// Geometria de un culpable en coordenadas del papel SIN plegar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CulpritGeom {
    Point([f64; 2]),
    Segment([[f64; 2]; 2]),
    Polygon(Vec<[f64; 2]>),
    /// Sin lugar en el papel (p. ej. papel no conexo, o un vertice que ni existe).
    None,
}
