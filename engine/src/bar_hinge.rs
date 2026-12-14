//! Modelo barra-bisagra con cierre de lazos.
//!
//! Resuelve la trayectoria de plegado rígido desde el estado plano hasta los
//! `target_fold_angle`, imponiendo las restricciones de lazo alrededor de cada
//! vértice interior vía multiplicadores de Lagrange (Newton-Raphson sobre el
//! sistema aumentado, con continuación en el parámetro de plegado).
//!
//! Referencia conceptual (NO dependencia): Freeform Origami / Rigid Origami
//! Simulator de Tachi. Implementación 100% propia en Rust.

use crate::cp::{CreaseId, CreasePattern, VertexId};
use crate::fold_state::{FoldFrame, FoldState};
use nalgebra::{DMatrix, DVector, Matrix3, Point3, Rotation3, Unit, Vector3};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use thiserror::Error;

/// Valor por defecto de [`BarHingeConfig::max_dense_folds`].
pub const DEFAULT_MAX_DENSE_FOLDS: usize = 1500;

#[derive(Debug, Clone)]
pub struct BarHingeConfig {
    /// Pasos de continuación desde plano (t=0) hasta objetivo (t=1).
    pub continuation_steps: usize,
    /// Tolerancia de convergencia de Newton-Raphson sobre el sistema aumentado.
    pub newton_tolerance: f64,
    pub max_newton_iterations: usize,
    /// Tope de pliegues para entrar en el álgebra DENSA cuando la ruta rápida no certifica el
    /// rango (ver [`sparse_route`]). Por encima, el solver devuelve
    /// [`RigidFoldError::TooLargeToCheck`] sin formar ninguna matriz densa: en un tablero de
    /// 12×12 serían horas y gigas. Hu Tao, el mayor patrón medido que termina, tiene 1 432.
    pub max_dense_folds: usize,
    /// Desde cuántos pliegues se prueba la ruta rápida (ver [`sparse_route`]). Por debajo, el
    /// solver es el de siempre bit a bit. Los bancos lo bajan para medir la ruta en patrones
    /// pequeños; producción deja el valor por defecto.
    pub fast_min_folds: usize,
}

impl Default for BarHingeConfig {
    fn default() -> Self {
        Self {
            continuation_steps: 100,
            // Se converge muy por debajo de 1e-9 para que el residuo geométrico
            // de cierre de lazos y de longitudes de barra quede con margen frente
            // al umbral duro de los tests (< 1e-9).
            newton_tolerance: 1e-12,
            max_newton_iterations: 50,
            max_dense_folds: DEFAULT_MAX_DENSE_FOLDS,
            fast_min_folds: sparse_route::FAST_MIN_FOLDS,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FoldTrajectory {
    /// Secuencia de fotogramas aceptados (cada uno satisface cierre de lazos
    /// y conservación de longitudes de barra dentro de tolerancia).
    pub frames: Vec<FoldFrame>,
    /// Grados de libertad detectados; el MVP exige `dof == 1`.
    pub dof: usize,
}

#[derive(Debug, Error)]
pub enum RigidFoldError {
    #[error("el cierre de lazos divergió en el vértice {vertex} (paso {step})")]
    LoopClosureDiverged { vertex: VertexId, step: usize },
    #[error("mecanismo con {detected} GDL; se requiere exactamente 1")]
    NotSingleDof { detected: usize },
    #[error("Jacobiano singular en el paso {step}")]
    Singular { step: usize },
    #[error(
        "el grafo de caras no es conexo ({reached} de {total} caras alcanzables \
         sin cruzar cortes): los cortes sueltan una pieza del papel (Fase 6.2)"
    )]
    DisconnectedFaces { reached: usize, total: usize },
    #[error(
        "la crease {crease} es un corte con un vértice interior: los vértices \
         de un corte deben ser de frontera (la cirugía de planarize lo \
         garantiza; un CP externo debe venir ya operado)"
    )]
    CutAtInteriorVertex { crease: usize },
    /// El patrón no tiene NINGUNA crease plegable (monte o valle). No es un
    /// mecanismo degenerado: es que no hay nada que plegar.
    ///
    /// Existe porque sin esta guarda se llegaba al SVD con una matriz 0×0 y
    /// nalgebra HACE PANIC («Cannot compute the SVD of an empty matrix»). En
    /// wasm un panic aborta el módulo: la hoja en blanco tumbaba la aplicación
    /// entera, que es el peor final posible para la entrada más inocente que
    /// existe — abrir la app y pulsar «Simular en 3D».
    #[error(
        "el patrón no tiene ninguna crease plegable (monte o valle): una hoja \
         sin pliegues no es un mecanismo, no hay nada que plegar"
    )]
    NoFoldCreases,
    /// El patrón es demasiado grande para COMPROBAR si pliega sin deformarse: la ruta rápida no
    /// certificó el rango y el álgebra densa que quedaba pasa del tope
    /// ([`BarHingeConfig::max_dense_folds`]).
    ///
    /// NO es un veredicto sobre el papel: no dice que sea rígido, ni que tenga 0 GDL, ni que no
    /// pliegue. Dice que no se midió. Quien lo consuma no puede deducir de aquí ningún conteo de
    /// grados de libertad ni ningún bloqueo.
    #[error(
        "demasiado grande para comprobar si pliega sin deformarse: {folds} pliegues y el \
         álgebra rápida no certifica el rango (el álgebra densa se limita a {limit})"
    )]
    TooLargeToCheck { folds: usize, limit: usize },
}

// ---------------------------------------------------------------------------
// Constantes numéricas
// ---------------------------------------------------------------------------

/// Ángulo de la semilla ligeramente plegada. El estado plano (t=0) es un punto
/// de bifurcación con Jacobiano singular; el rango y el modo de mecanismo se
/// evalúan en este estado semilla para elegir la rama correcta.
const SEED_FOLD: f64 = 0.1;
/// Tope del paso de Newton al proyectar la semilla a la variedad.
///
/// # Por qué hace falta acotarlo, que es un fallo que no se ve venir
///
/// Porque sin tope Newton se DISPARA, y encima «converge». Las restricciones de
/// cierre son productos de matrices de rotación, o sea PERIÓDICAS en los
/// ángulos: un ángulo de 152.289 radianes —unas veinticuatro mil vueltas— las
/// satisface exactamente igual que su equivalente en `[−π, π]`. Así que el
/// residuo bajaba a `3.6e-11` y el bucle daba el trabajo por bueno.
///
/// El daño venía después. El Jacobiano se calcula por diferencias finitas con
/// paso [`FD_EPS`] (`1e-7`), y un `f64` de magnitud `1e5` tiene una resolución
/// absoluta de unos `1e-11`: la derivada numérica en ese punto es RUIDO. Medido
/// sobre un Miura 3×3 de libro, el espectro salía
/// `1.83 … 1.83e-2, 8.9e-10, 4.6e-10, …` — seis valores hundidos en el ruido, y
/// el detector concluía 6 grados de libertad en un patrón que tiene 1.
///
/// El síntoma era `NotSingleDof` en teselaciones perfectamente plegables, y de
/// ahí que el visor cayera al plegado por física —aproximado— en casos donde
/// existía la trayectoria rígida exacta.
///
/// El valor es el propio [`SEED_FOLD`]: la proyección debe MOVER la semilla lo
/// justo para ponerla sobre la variedad, no llevársela a otro sitio.
const SEED_STEP_LIMIT: f64 = SEED_FOLD;

/// Amplitud máxima que puede tener la semilla proyectada.
///
/// Un cuarto de vuelta. La semilla es, por definición, un estado LIGERAMENTE
/// plegado que sirve para salir de la bifurcación plana y medir el rango ahí; si
/// la proyección la deja más doblada que esto es que se ha ido a otra parte, y
/// lo medido allí no describe el patrón. Ver [`SEED_STEP_LIMIT`].
const SEED_MAX_ANGLE: f64 = std::f64::consts::FRAC_PI_2;

/// Umbral de valor singular para decidir el rango del Jacobiano de restricciones.
const RANK_TOL: f64 = 1e-6;
/// Paso de diferencias finitas centrales para el Jacobiano.
const FD_EPS: f64 = 1e-7;

/// Invariantes duros que los tests verifican en cada frame aceptado:
/// 1. Producto de rotaciones alrededor de cada vértice interior = identidad
///    (residuo de matriz < 1e-9).
/// 2. Longitudes de barra conservadas (< 1e-9 relativo).
///
/// # Enfoque numérico
///
/// El estado se parametriza por los ángulos diédricos de las creases plegables
/// (Mountain/Valley). Para cada vértice interior se impone el cierre de lazo:
/// el producto ordenado de rotaciones `Rx(ρ_i)·Rz(α_i)` alrededor del vértice
/// (fold diédrico + sector plano) debe ser la identidad. La parte antisimétrica
/// de esa matriz da un residuo de 3 escalares por vértice.
///
/// El solver:
/// 1. Detecta los GDL como `n_pliegues − rango(J)` evaluando el Jacobiano de
///    restricciones en un estado ligeramente plegado (evita la singularidad del
///    estado plano). Exige exactamente 1 GDL.
/// 2. Elige una crease conductora (la de mayor componente en el modo de
///    mecanismo, con el SIGNO tomado de `target_fold_angle` para seleccionar la
///    rama) y CONDUCE su ángulo por continuación de 0 al objetivo.
/// 3. En cada paso resuelve por Newton-Raphson (mínimos cuadrados) los ángulos
///    libres para cerrar todos los lazos, arrancando desde el modo de mecanismo.
/// 4. Reconstruye las posiciones 3D por BFS sobre el grafo de caras aplicando
///    las rotaciones diédricas; así las longitudes de barra se conservan por
///    construcción y el cierre de lazos es la única restricción a resolver.
///
/// Los `target_fold_angle` de las creases NO conductoras se usan solo como guía
/// de signo/rama, no como restricción dura frame a frame (ver `docs/cp-format.md`).
pub fn bar_hinge_solve(
    cp: &CreasePattern,
    config: &BarHingeConfig,
) -> Result<FoldTrajectory, RigidFoldError> {
    bar_hinge_solve_route(cp, config, SolverRoute::Auto)
}

/// Qué álgebra usa el solver para proyectar la semilla y medir el rango.
///
/// `Auto` es la de producción: con [`sparse_route::FAST_MIN_FOLDS`] pliegues o más prueba antes la
/// ruta rápida (Cholesky dispersa) y solo si certifica rango completo la da por buena. `Dense` es
/// el solver de SIEMPRE, sin ruta rápida: queda alcanzable para que las pruebas y los bancos
/// comparen contra él.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolverRoute {
    Auto,
    Dense,
}

/// El gancho de cancelación, con memoria: una vez que `keep_going` dice `false` no se vuelve a
/// llamar y todo lo que queda sale rápido. El solver entero es una cadena de piezas caras
/// (cada SVD, cada paso de Newton, cada candidato de rama, cada paso de continuación) y cada una
/// consulta [`Go::ok`] ANTES de empezar; si dice `false` la pieza devuelve lo que devolvería un
/// fallo cualquiera, y quien llamó mira [`Go::cancelled`] para tirar el resultado.
///
/// `pub` para que `validate` lo reutilice; no forma parte de la API pública del crate.
#[doc(hidden)]
pub struct Go<'a> {
    keep_going: &'a dyn Fn() -> bool,
    cancelled: std::cell::Cell<bool>,
}

fn siempre() -> bool {
    true
}

impl<'a> Go<'a> {
    pub fn new(keep_going: &'a dyn Fn() -> bool) -> Self {
        Self { keep_going, cancelled: std::cell::Cell::new(false) }
    }

    /// El gancho de las firmas de siempre: nunca cancela.
    pub fn always() -> Go<'static> {
        Go { keep_going: &siempre, cancelled: std::cell::Cell::new(false) }
    }

    /// ¿Se sigue? `false` para siempre en cuanto el gancho lo dijo una vez.
    pub fn ok(&self) -> bool {
        if self.cancelled.get() {
            return false;
        }
        if (self.keep_going)() {
            true
        } else {
            self.cancelled.set(true);
            false
        }
    }

    pub fn cancelled(&self) -> bool {
        self.cancelled.get()
    }
}

/// Lo que devuelve el solver al cancelarse. NADIE lo ve: [`bar_hinge_solve_with`] mira
/// `Go::cancelled` y devuelve `None` en su lugar.
fn cancelado() -> RigidFoldError {
    RigidFoldError::NoFoldCreases
}

/// [`bar_hinge_solve`] con un gancho de cancelación: `keep_going` se consulta antes de cada
/// pieza cara (cada paso de Newton, cada SVD, cada candidato de rama, cada paso de continuación
/// y de varios GDL). Si dice `false`, devuelve `None` en cuanto acaba la pieza en curso; el
/// resultado parcial se tira. Con `|| true` da EXACTAMENTE lo de [`bar_hinge_solve`].
pub fn bar_hinge_solve_with(
    cp: &CreasePattern,
    config: &BarHingeConfig,
    keep_going: &dyn Fn() -> bool,
) -> Option<Result<FoldTrajectory, RigidFoldError>> {
    let go = Go::new(keep_going);
    let r = solve_core(cp, config, SolverRoute::Auto, &go);
    (!go.cancelled()).then_some(r)
}

/// El cuerpo de [`bar_hinge_solve`], con la ruta del álgebra a elegir. Pública y oculta solo para
/// que las pruebas y los bancos de otros crates comparen contra la ruta `Dense`.
#[doc(hidden)]
pub fn bar_hinge_solve_route(
    cp: &CreasePattern,
    config: &BarHingeConfig,
    route: SolverRoute,
) -> Result<FoldTrajectory, RigidFoldError> {
    solve_core(cp, config, route, &Go::always())
}

/// Lo que de verdad resuelve; ver [`bar_hinge_solve_with`] y [`bar_hinge_solve_route`].
pub(crate) fn solve_core(
    cp: &CreasePattern,
    config: &BarHingeConfig,
    route: SolverRoute,
    go: &Go,
) -> Result<FoldTrajectory, RigidFoldError> {
    let tol = config.newton_tolerance;
    if !go.ok() {
        return Err(cancelado());
    }
    let interior: Vec<VertexId> = cp.interior_vertices().collect();
    let n_creases = cp.creases.len();

    // Defensas de la Fase 6.2 para CPs con cortes que NO pasaron por la
    // cirugía de `planar` (p. ej. JSON externo). (a) Un corte con vértice
    // interior contaminaría el cierre de lazos como conector rígido; (b) si
    // los cortes desconectan el grafo de caras, la reconstrucción BFS dejaría
    // la pieza suelta plana EN SILENCIO — mejor un error tipado.
    for (ci, c) in cp.creases.iter().enumerate() {
        if c.assignment == crate::cp::CreaseAssignment::Cut
            && (!cp.vertices[c.v0].is_boundary || !cp.vertices[c.v1].is_boundary)
        {
            return Err(RigidFoldError::CutAtInteriorVertex { crease: ci });
        }
    }
    if !cp.faces.is_empty() {
        let mut crease_faces: Vec<Vec<usize>> = vec![Vec::new(); n_creases];
        for (fi, face) in cp.faces.iter().enumerate() {
            for (ci, cr) in cp.creases.iter().enumerate() {
                if face.vertices.contains(&cr.v0) && face.vertices.contains(&cr.v1) {
                    crease_faces[ci].push(fi);
                }
            }
        }
        let mut face_adj: Vec<Vec<usize>> = vec![Vec::new(); cp.faces.len()];
        for (ci, fs) in crease_faces.iter().enumerate() {
            if cp.creases[ci].assignment == crate::cp::CreaseAssignment::Cut {
                continue;
            }
            if fs.len() == 2 {
                face_adj[fs[0]].push(fs[1]);
                face_adj[fs[1]].push(fs[0]);
            }
        }
        let mut seen = vec![false; cp.faces.len()];
        seen[0] = true;
        let mut reached = 1usize;
        let mut queue = VecDeque::from([0usize]);
        while let Some(f) = queue.pop_front() {
            for &g in &face_adj[f] {
                if !seen[g] {
                    seen[g] = true;
                    reached += 1;
                    queue.push_back(g);
                }
            }
        }
        if reached < cp.faces.len() {
            return Err(RigidFoldError::DisconnectedFaces { reached, total: cp.faces.len() });
        }
    }

    // Variables: ángulos diédricos de las creases plegables (Mountain/Valley).
    let fold_creases: Vec<usize> = cp
        .creases
        .iter()
        .enumerate()
        .filter(|(_, c)| c.assignment.is_fold())
        .map(|(i, _)| i)
        .collect();
    let p = fold_creases.len();
    // Sin creases plegables no hay variables, y todo lo que sigue —el Newton, el
    // Jacobiano, el SVD del Gram p×p— opera sobre matrices VACÍAS. nalgebra hace
    // panic ahí, así que la hoja en blanco tumbaba la aplicación. Se corta antes,
    // con un error que nombra la causa.
    if p == 0 {
        return Err(RigidFoldError::NoFoldCreases);
    }

    // Semilla ligeramente plegada usando los signos de los objetivos: elige la
    // rama de plegado y aleja del punto de bifurcación plano.
    let mut seed = vec![0.0; n_creases];
    for &c in &fold_creases {
        seed[c] = SEED_FOLD * branch_sign(cp.creases[c].target_fold_angle);
    }

    // BUG-001, CERRADO — y lo que ocupó su sitio.
    //
    // # Lo que era, y la medida que lo da por cerrado
    //
    // El estado plano es un punto de bifurcación, y la rama del PLIEGUE SIMPLE
    // —doblar por una línea y dejar el resto quieto— es un movimiento rígido
    // perfectamente legítimo del papel. Este solver la elegía casi siempre:
    // contando pliegues que llegaban a doblarse, 2 de 4 en un Miura 2×2, 3 de 12
    // en un 3×3 y 4 de 24 en un 4×4, con lo que `physics::rigid_trajectory` los
    // rechazaba y caían al plegado aproximado por física.
    //
    // Con la RAMA DE SEGUNDO ORDEN ([`second_order_branch`]) y su criterio de
    // PARTICIPACIÓN, eso ya no pasa. Medido sobre los patrones del generador,
    // pidiendo el plegado completo con los signos del dibujo:
    //
    // | patrón     | antes    | ahora     | signos | camino del visor |
    // |------------|----------|-----------|--------|------------------|
    // | Miura 2×2  | 2 de 4   | **4/4**   | ok     | RÍGIDO           |
    // | Miura 3×3  | 3 de 12  | **12/12** | ok     | RÍGIDO           |
    // | Miura 4×4  | 4 de 24  | **24/24** | ok     | RÍGIDO           |
    //
    // Los tres salen con 0.00 % de deformación. El test que lo fija está en
    // `engine/tests/branch_test.rs`; sin él esto se puede volver a romper sin
    // que nada avise, que es como estuvo roto tanto tiempo.
    //
    // # Lo que NO era BUG-001, y por qué conviene no confundirlo
    //
    // La familia waterbomb sigue cayendo al camino de física, y durante un rato
    // pareció el mismo fallo. No lo es: cada celda tiene un vértice interior que
    // es un CRUCE DE RECTAS, y ahí el pliegue simple no es que el solver lo
    // prefiera — es que **es lo único que sale del plano**. Está medido en
    // [`straight_cross_vertices`]. El solver acierta al devolverlo.
    //
    // # Los tres caminos descartados en su día, que siguen sin servir
    //
    // Lo que se arregló aquí (más abajo) es que la semilla se proyecte a la
    // variedad antes de medir el rango. Lo que NO está arreglado es la elección
    // de RAMA: el estado plano es un punto de bifurcación, y la rama del PLIEGUE
    // SIMPLE —doblar por una línea y dejar el resto quieto— es un movimiento
    // rígido legítimo del papel que este solver acaba eligiendo casi siempre.
    // Contando pliegues que llegan a doblarse de verdad en la trayectoria que
    // sale: 2 de 4 en un Miura 2×2, 3 de 12 en un 3×3, 4 de 24 en un 4×4.
    //
    // El coste es concreto: `physics::rigid_trajectory` mide eso y RECHAZA la
    // trayectoria, así que esos patrones caen al plegado por física —aproximado,
    // con un 6–14 % de deformación— pudiendo plegarse exactos.
    //
    // # Lo probado y MEDIDO que no sirve
    //
    // 1. **Tirón tangencial hacia la intención al proyectar la semilla**: sumar
    //    a la corrección normal la parte del deseo que vive en el núcleo, para
    //    empujar hacia «todos los pliegues doblados como se dibujaron». No
    //    cambia de rama y además ROMPE casos que funcionaban (el waterbomb 1×1
    //    baja de 4/4 a 2/4; un Miura 3×3 de libro pasa de 1 GDL a 2). Las ramas
    //    solo se tocan EN EL PLANO: una vez fuera, no se salta de una a otra
    //    moviéndose por la variedad.
    //
    // 2. **Arrancar la continuación desde los objetivos declarados** en vez de
    //    desde el modo de mecanismo, para que el primer paso apunte a la rama
    //    del dibujo. Mismos números exactos: 3/12 y 4/24.
    //
    // 3. **Proyectar la dirección declarada sobre el núcleo del Jacobiano EN EL
    //    ESTADO PLANO** —que es donde conviven todas las ramas— y usar eso como
    //    modo. Mismos números exactos otra vez.
    //
    // Que los tres den lo MISMO es el dato que importa: la continuación
    // converge al mismo sitio venga de donde venga. O sea que la rama no la
    // decide el arranque sino el Newton de cada paso, que con la conductora
    // fijada resuelve por mínimos cuadrados y se queda con la solución de NORMA
    // MÍNIMA — la que deja pequeños los demás ángulos.
    //
    // # Lo que se sabe ahora, tras instrumentar la bifurcación
    //
    // Midiendo el Jacobiano EN EL ESTADO PLANO —que es donde se decide la rama—
    // sobre un Miura de libro con un solo vértice interior y cuatro pliegues:
    //
    //   valores singulares: 1.524  1.296  4.9e-9  0.0     -> NÚCLEO de dimensión 2
    //     rama 1:  +0.000  -0.493  -0.615  -0.615
    //     rama 2:  -0.754  -0.571  +0.229  +0.229
    //     deseo:   -1.000  -1.000  -1.000  +1.000
    //
    // Hay DOS ramas, como se sospechaba. Pero el dato que importa es otro: en
    // las dos, las componentes tercera y cuarta —los dos tramos verticales que
    // se juntan en el vértice— son IGUALES. Y el dibujo los pide OPUESTOS, que
    // es lo que dice el 3:1 de Maekawa. Ninguna combinación del núcleo puede
    // hacer eso: la dirección declarada NO ES un movimiento de primer orden, y
    // al proyectarla se pierde el 29 % de su norma.
    //
    // Y sin embargo el estado plegado SÍ existe. Evaluando el residuo de cierre
    // con todos los pliegues a la vez en su sentido declarado:
    //
    //   θ =   0°  ->  1.6e-16      (plano)
    //   θ =  90°  ->  2.3e0        (no cierra)
    //   θ = 180°  ->  3.2e-16      (CIERRA)
    //
    // O sea que el destino es alcanzable y el camino no pasa por ahí: en un
    // Miura las magnitudes de los ángulos son DISTINTAS entre pliegues a lo
    // largo del recorrido, y la familia «todos iguales» solo cierra en los dos
    // extremos.
    //
    // Conclusión: el modo del Miura no es tangente al estado plano en el sentido
    // que este solver busca. Es una rama de orden superior, y encontrarla pide
    // análisis de SEGUNDO orden en la bifurcación — no un arranque distinto ni
    // una regularización del paso, que es lo que se probó y falló.
    //
    // # Por dónde iría
    //
    // Por el análisis de segundo orden en la bifurcación: con el núcleo del plano
    // ya calculado, buscar las direcciones que además satisfacen la condición
    // cuadrática del cierre, que son las ramas REALES. La del Miura tiene que
    // salir de ahí, porque su estado final cierra exacto.
    //
    // Lo que NO hay que volver a intentar es regularizar el Newton de cada paso
    // hacia los objetivos —que es lo que yo mismo escribí aquí antes de medir la
    // bifurcación—: el problema no es a qué solución converge cada paso sino que
    // la rama que se persigue no es tangente al plano.
    //
    // ---
    //
    // BUG-001: la semilla cruda está FUERA de la variedad de restricciones y
    // el núcleo de J^T·J medido ahí sale contaminado por el segundo modo de la
    // bifurcación plana, lo que puede elegir una conductora de la rama de
    // pliegue simple. Se proyecta la semilla a la variedad (Newton en mínimos
    // cuadrados sobre TODAS las creases plegables) antes de medir el Jacobiano;
    // los signos de la semilla preservan la rama elegida por los targets.
    let SeedRank { dof, kernel: kernel_row } =
        project_seed_and_rank(cp, &interior, &fold_creases, config, route, go, seed)?;
    if go.cancelled() {
        return Err(cancelado());
    }
    if dof == 0 {
        // Sin grados de libertad no hay mecanismo: el papel es rígido.
        return Err(RigidFoldError::NotSingleDof { detected: dof });
    }
    if dof > 1 {
        // VARIOS grados de libertad: no hay una conductora que los fije todos, y
        // el recorrido se elige conduciendo TODAS las creases hacia su objetivo.
        // Ver [`multi_dof_trajectory`].
        let recorrido = multi_dof_trajectory(cp, &interior, &fold_creases, n_creases, config, go)
            .ok_or(RigidFoldError::NotSingleDof { detected: dof })?;
        if go.cancelled() {
            return Err(cancelado());
        }
        let frames: Vec<FoldFrame> = recorrido.iter().map(|a| build_frame(cp, a)).collect();
        return Ok(FoldTrajectory { frames, dof });
    }

    // Modo de mecanismo: vector singular derecho del menor valor singular (con 1 GDL,
    // `project_seed_and_rank` lo devuelve siempre).
    // Con 1 GDL el rango entrega siempre el modo; el `ok_or` es para que ni lo imposible sea un
    // panic (en wasm un panic mata la app).
    let kernel_row = kernel_row.ok_or(RigidFoldError::NotSingleDof { detected: dof })?;
    let mut kernel = vec![0.0; n_creases];
    for (idx, &c) in fold_creases.iter().enumerate() {
        kernel[c] = kernel_row[idx];
    }

    // RAMA DE SEGUNDO ORDEN. El modo de arriba sale del núcleo medido en la
    // semilla, y ese núcleo no distingue entre ramas: en el plano conviven
    // varias, y el solver acababa siempre en la del PLIEGUE SIMPLE. Ver
    // [`second_order_branch`], que impone la condición que sí las separa.
    //
    // Si la devuelve, manda ella. Si no —porque no hay bifurcación o porque no
    // se encuentra una rama limpia— se sigue con el modo de la semilla, que es
    // lo que había y funciona en los patrones de un solo vértice.
    let deseo: Vec<f64> =
        fold_creases.iter().map(|&c| branch_sign(cp.creases[c].target_fold_angle)).collect();
    if let Some(v) =
        second_order_branch(cp, &interior, &fold_creases, &vec![0.0; n_creases], &deseo, go)
    {
        for (idx, &c) in fold_creases.iter().enumerate() {
            kernel[c] = v[idx];
        }
    }
    if go.cancelled() {
        return Err(cancelado());
    }

    // Crease conductora: la de mayor amplitud en el modo de mecanismo.
    let driver = *fold_creases
        .iter()
        .max_by(|&&a, &&b| kernel[a].abs().partial_cmp(&kernel[b].abs()).unwrap())
        .expect("existe al menos una crease plegable");
    let driver_target = cp.creases[driver].target_fold_angle;
    let driver_sign = branch_sign(driver_target);
    // Orienta el modo de mecanismo para plegar en la dirección del objetivo.
    if kernel[driver].signum() * driver_sign < 0.0 {
        for &c in &fold_creases {
            kernel[c] = -kernel[c];
        }
    }
    // Objetivo del parámetro de continuación (ángulo de la conductora). Si el
    // objetivo provisional es 0, se usa π/2 con el signo de la rama.
    let target_drive = if driver_target != 0.0 {
        driver_target
    } else {
        driver_sign * std::f64::consts::FRAC_PI_2
    };

    let free: Vec<usize> = fold_creases.iter().copied().filter(|&c| c != driver).collect();

    let n = config.continuation_steps.max(1);

    // Arranque desde el modo de mecanismo escalado al primer paso: excelente
    // aproximación inicial que evita la singularidad del estado plano.
    let mut fold_angles = vec![0.0; n_creases];
    let scale = (target_drive / n as f64) / kernel[driver];
    for &c in &fold_creases {
        fold_angles[c] = scale * kernel[c];
    }

    // CAMINO HACIA ATRÁS primero, si el estado plegado del dibujo cierra: ahí la
    // rama no hay que adivinarla. Ver [`backward_trajectory`].
    if let Some(recorrido) =
        backward_trajectory(cp, &interior, &fold_creases, n_creases, config, go)
    {
        let frames: Vec<FoldFrame> = recorrido.iter().map(|a| build_frame(cp, a)).collect();
        return Ok(FoldTrajectory { frames, dof });
    }

    let mut frames = Vec::with_capacity(n + 1);
    // Frame plano (t=0): cierra trivialmente y conserva longitudes.
    frames.push(build_frame(cp, &vec![0.0; n_creases]));

    if go.cancelled() {
        return Err(cancelado());
    }
    for k in 1..=n {
        let dk = (k as f64 / n as f64) * target_drive;
        fold_angles[driver] = dk;

        // Newton-Raphson (mínimos cuadrados) sobre los ángulos libres.
        let mut converged = false;
        for _ in 0..config.max_newton_iterations.max(1) {
            if !go.ok() {
                return Err(cancelado());
            }
            let g = constraints(cp, &interior, &fold_angles);
            if g.norm() < tol {
                converged = true;
                break;
            }
            let j = constraint_jacobian(cp, &interior, &fold_angles, &free);
            let delta = least_squares_step(&j, &g);
            if !delta.iter().all(|x| x.is_finite()) {
                break;
            }
            for (idx, &c) in free.iter().enumerate() {
                fold_angles[c] += delta[idx];
            }
        }

        if !converged {
            // El lazo no cierra: patrón no rígidamente plegable en este estado.
            let worst = interior
                .iter()
                .copied()
                .max_by(|&a, &b| {
                    vertex_loop_closure_residual(cp, a, &fold_angles)
                        .partial_cmp(&vertex_loop_closure_residual(cp, b, &fold_angles))
                        .unwrap()
                })
                .unwrap_or(0);
            return Err(RigidFoldError::LoopClosureDiverged { vertex: worst, step: k });
        }

        frames.push(build_frame(cp, &fold_angles));
    }

    Ok(FoldTrajectory { frames, dof })
}

/// Se llama justo ANTES de formar cualquier matriz densa de `J`. Con la ruta `Auto` y más
/// pliegues que `max_dense_folds`, el solver se niega: [`RigidFoldError::TooLargeToCheck`].
fn ensure_dense_allowed(
    p: usize,
    route: SolverRoute,
    config: &BarHingeConfig,
) -> Result<(), RigidFoldError> {
    if route == SolverRoute::Auto && p > config.max_dense_folds {
        return Err(RigidFoldError::TooLargeToCheck { folds: p, limit: config.max_dense_folds });
    }
    #[cfg(test)]
    sparse_route::cuenta_denso();
    Ok(())
}

/// Lo que entrega [`project_seed_and_rank`].
struct SeedRank {
    /// Grados de libertad: `p − rango(J)` en la semilla.
    dof: usize,
    /// Modo de mecanismo (fila `p−1` de `Vᵀ` del Gram), SOLO con `dof == 1`.
    kernel: Option<Vec<f64>>,
}

/// Proyecta la semilla a la variedad (Newton acotado) y mide el rango de `J` en ella.
///
/// Con `route == Auto` y [`sparse_route::FAST_MIN_FOLDS`] pliegues o más, el paso de Newton y el
/// rango se intentan primero por la ruta rápida (Cholesky dispersa, ver [`sparse_route`]), que
/// solo actúa si certifica rango completo; si no, es el álgebra de siempre, sin cambios. Por
/// debajo de ese tamaño el código es el de siempre bit a bit.
fn project_seed_and_rank(
    cp: &CreasePattern,
    interior: &[VertexId],
    fold_creases: &[usize],
    config: &BarHingeConfig,
    route: SolverRoute,
    go: &Go,
    mut seed: Vec<f64>,
) -> Result<SeedRank, RigidFoldError> {
    let p = fold_creases.len();
    let fast = (route == SolverRoute::Auto && p >= config.fast_min_folds)
        .then(|| sparse_route::FastRoute::new(cp, interior, fold_creases));
    let raw_seed = seed.clone();
    let tol = config.newton_tolerance;
    for _ in 0..config.max_newton_iterations.max(1) {
        if !go.ok() {
            return Ok(SeedRank { dof: 0, kernel: None });
        }
        let g = constraints(cp, interior, &seed);
        if g.norm() < tol {
            break;
        }
        let delta = match fast.as_ref().and_then(|f| f.step(&seed, &g)) {
            Some(d) => DVector::from_vec(d),
            None => {
                ensure_dense_allowed(p, route, config)?;
                let j = constraint_jacobian(cp, interior, &seed, fold_creases);
                least_squares_step(&j, &g)
            }
        };
        if !delta.iter().all(|x| x.is_finite()) {
            break;
        }
        // Paso ACOTADO. Sin esto Newton se DISPARA, y no de forma visible: ver
        // [`SEED_STEP_LIMIT`].
        let norm = delta.iter().fold(0.0_f64, |m, x| m + x * x).sqrt();
        let escala = if norm > SEED_STEP_LIMIT { SEED_STEP_LIMIT / norm } else { 1.0 };
        for (idx, &c) in fold_creases.iter().enumerate() {
            seed[c] += delta[idx] * escala;
        }
    }
    // La semilla proyectada tiene que seguir siendo lo que es: un estado
    // LIGERAMENTE plegado. Si se salió de ahí —por abajo colapsando al plano o
    // por arriba disparándose— no sirve para medir el rango, y se vuelve a la
    // cruda: mejor un núcleo contaminado que uno medido sobre ruido.
    let seed_amplitude = fold_creases.iter().map(|&c| seed[c].abs()).fold(0.0, f64::max);
    // El rango es cerrado por los dos lados a propósito, y `seed_amplitude`
    // nunca es NaN: sale de `fold(0.0, f64::max)`, y `f64::max` devuelve el otro
    // operando ante un NaN, así que el acumulador arranca y se queda en números.
    if !(SEED_FOLD * 0.1..=SEED_MAX_ANGLE).contains(&seed_amplitude) {
        seed = raw_seed;
    }

    // Detección de GDL: rango del Jacobiano de restricciones en la semilla.
    // Se usa J^T·J (p×p) para poder recuperar TAMBIÉN el vector del núcleo
    // (modo de mecanismo), que un SVD reducido de J (3n×p, con 3n<p) no expone.
    //
    // La ruta rápida da el rango sin formar ninguna matriz densa cuando CERTIFICA rango completo
    // por bloques. Con 0 o con 2 o más GDL eso basta (no hace falta el núcleo); con 1 GDL se
    // necesita el vector del núcleo y sale del Gram denso de siempre.
    if !go.ok() {
        return Ok(SeedRank { dof: 0, kernel: None });
    }
    let certificado = fast.as_ref().and_then(|f| f.dof(&seed));
    if let Some(dof) = certificado.filter(|&d| d != 1) {
        return Ok(SeedRank { dof, kernel: None });
    }
    if !go.ok() {
        return Ok(SeedRank { dof: 0, kernel: None });
    }
    ensure_dense_allowed(p, route, config)?;
    let j_seed = constraint_jacobian(cp, interior, &seed, fold_creases);
    let gram = j_seed.transpose() * &j_seed;
    let svd = gram.clone().svd(true, true);
    let sv = &svd.singular_values;
    // Los valores singulares de J^T·J son los cuadrados de los de J.
    let rank = sv.iter().filter(|&&s| s.sqrt() > RANK_TOL).count();
    let dof = p.saturating_sub(rank);
    let kernel = (dof == 1).then(|| {
        let v_t = svd.v_t.as_ref().expect("SVD calculado con vectores singulares");
        (0..p).map(|idx| v_t[(p - 1, idx)]).collect()
    });
    Ok(SeedRank { dof, kernel })
}

/// Cuánto puede desviarse de recta un par de creases y seguir contando como
/// colineal, en radianes.
///
/// Ajustado: los dibujos que producen esta figura la producen EXACTA (una recta
/// que pasa por el vértice, un cuadrado con sus diagonales, una rejilla), así
/// que el umbral solo tiene que absorber el redondeo de la planarización. Y
/// tiene que ser tacaño, porque la obstrucción es de la recta exacta: un cruce
/// a 0.1° de la recta ya tiene rama.
const COLLINEAR_TOL: f64 = 1e-9;

/// Vértices interiores que son un CRUCE DE RECTAS: cuatro creases formando dos
/// rectas que se cortan.
///
/// # Qué certifica esto, que es lo importante
///
/// Que en ese vértice **no hay plegado rígido que salga del plano moviendo las
/// cuatro creases**. Solo salen los dos pliegues simples: doblar por una recta y
/// dejar la otra quieta. No es una limitación del solver — es del papel.
///
/// # Lo MEDIDO
///
/// Muestreando el conjunto de soluciones del cierre esférico del vértice (3000
/// arranques aleatorios, descenso por coordenadas hasta residuo < 1e-9) y
/// clasificando cada solución por qué creases quedan activas:
///
/// | cruce a | soportes hallados                              |
/// |---------|------------------------------------------------|
/// | 90°     | `0x0x`, `x0x0`, `PxPx`, `xPxP` — y NADA más    |
/// | 60°     | los dos simples, y `xxxx`                      |
/// | 45/70/110° | ídem                                        |
///
/// A 90° la familia con las cuatro activas ni siquiera existe. En los demás
/// ángulos existe, y por eso hubo que mirarla de cerca: **no llega al plano**.
/// Fijando una crease en valores pequeños y dejando las otras tres libres, con
/// 300 arranques por punto:
///
/// | ρ fijada | 45°     | 70°     | 110°    |
/// |----------|---------|---------|---------|
/// | 0.05     | —       | —       | —       |
/// | 0.10     | 2 de 4  | 2 de 4  | —       |
/// | 0.40     | 2 de 4  | 2 de 4  | 2 de 4  |
/// | 0.80     | 4 de 4  | 4 de 4  | 4 de 4  |
///
/// Y esas soluciones de cuatro tienen la otra recta ya a 147–215°, o sea
/// prácticamente plegada del todo: son «dobla una recta hasta el final, y
/// entonces la otra puede moverse sobre el papel doblado». Cerca del plano solo
/// está el pliegue simple, a cualquier ángulo. Por eso el criterio es la
/// COLINEALIDAD y no el ángulo entre las rectas.
///
/// # Para qué sirve saberlo
///
/// Para no mentir. Sin esto, un patrón así cae al plegado por física y el visor
/// dice «el simulador no ha encontrado la forma exacta — es un límite del
/// simulador, no un fallo de tu dibujo». La primera mitad es falsa y la segunda
/// también: no hay forma rígida que encontrar, y sí es una propiedad del dibujo
/// —una buena, además: el papel de verdad se curva para plegar esto—.
///
/// # El límite, declarado
///
/// Solo se certifica el GRADO 4, que es lo medido. Un vértice de grado 8 con
/// todas sus creases emparejadas en rectas (el centro de un waterbomb 2×2) no
/// entra aquí aunque se le parezca: no lo he medido, y afirmarlo sería exactamente
/// el tipo de generalización que el barrido de ángulos ya me tumbó una vez.
pub fn straight_cross_vertices(cp: &CreasePattern) -> Vec<VertexId> {
    cp.interior_vertices()
        .filter(|&v| {
            let star = cp.vertex_star(v);
            if star.len() != 4 {
                return false;
            }
            // `vertex_star` viene ordenada por ángulo polar, así que las
            // candidatas a opuestas son la `i` y la `i+2`.
            let dir = |c: CreaseId| {
                let ci = &cp.creases[c];
                let otro = if ci.v0 == v { ci.v1 } else { ci.v0 };
                let d = cp.vertices[otro].position - cp.vertices[v].position;
                let n = d.norm();
                (n > 0.0).then(|| d / n)
            };
            (0..2).all(|i| {
                match (dir(star[i]), dir(star[i + 2])) {
                    // Opuestas = suma nula: misma recta, sentidos contrarios.
                    (Some(a), Some(b)) => (a + b).norm() <= COLLINEAR_TOL,
                    _ => false,
                }
            })
        })
        .collect()
}

/// Vértices INTERIORES donde el papel es RÍGIDO por pura geometría local: los
/// que explican un `rigid_dof == Some(0)`. Responde DÓNDE, que el conteo de GDL
/// no dice.
///
/// Dos casos, los mismos que el aviso del cliente describe al usuario (contando
/// solo pliegues reales, montaña o valle):
/// - grado 2 con los dos pliegues EN ÁNGULO (una V): sin recta que gire, no hay
///   movimiento posible. Dos pliegues colineales sí giran (son una recta).
/// - grado 3 sin ningún par colineal (tres direcciones distintas). Con un par
///   colineal (una T) el papel sí gira por la recta, así que no se acusa.
///
/// Es una condición SUFICIENTE y local: puede haber otros bloqueos globales que
/// no aparecen aquí; en ese caso la lista sale vacía y el aviso no inventa un
/// sitio. Reutiliza `COLLINEAR_TOL` (misma noción de «opuestas» que
/// [`straight_cross_vertices`]).
pub fn rigid_blocking_vertices(cp: &CreasePattern) -> Vec<VertexId> {
    cp.interior_vertices()
        .filter(|&v| {
            // Direcciones unitarias de los pliegues REALES que salen de `v`.
            let dirs: Vec<_> = cp
                .vertex_star(v)
                .into_iter()
                .filter(|&c| cp.creases[c].assignment.is_fold())
                .filter_map(|c| {
                    let ci = &cp.creases[c];
                    let otro = if ci.v0 == v { ci.v1 } else { ci.v0 };
                    let d = cp.vertices[otro].position - cp.vertices[v].position;
                    let n = d.norm();
                    (n > 0.0).then(|| d / n)
                })
                .collect();
            let opuestas = |a: usize, b: usize| (dirs[a] + dirs[b]).norm() <= COLLINEAR_TOL;
            match dirs.len() {
                2 => !opuestas(0, 1),
                3 => !(opuestas(0, 1) || opuestas(0, 2) || opuestas(1, 2)),
                _ => false,
            }
        })
        .collect()
}

/// Cuántos pliegues puede tener este patrón A MEDIO DOBLAR a la vez sin estirar
/// el papel. Cota superior.
///
/// # Qué pregunta responde
///
/// «¿Cuánto de esta figura se puede plegar de verdad?». El motor sabía decir que
/// un patrón no tiene plegado rígido ([`straight_cross_vertices`]) pero no
/// CUÁNTO le falta, y sin ese número no se puede distinguir un plegado que se
/// queda a un pelo de uno que solo dobla la mitad del papel.
///
/// Cuenta pliegues en ángulo INTERMEDIO: ni planos (0) ni cerrados del todo
/// (±π). Los dos extremos están permitidos siempre —de hecho el estado
/// completamente plegado, con TODO a ±π, es isométrico exacto: medido, cierra
/// con residuo 3.5e-16 en el waterbomb 1×1 y 1.7e-11 en el 3×3—. Lo que esta
/// cota acota es el CAMINO, no el destino.
///
/// # De dónde sale
///
/// De la medida de [`straight_cross_vertices`]: en un cruce de rectas, con
/// ángulos intermedios **solo una de las dos rectas puede estar activa**. Así
/// que cada cruce obliga a dos de sus cuatro creases a estar en un extremo, y la
/// cota es `pliegues − 2·(cruces independientes)`.
///
/// «Independientes» = que no compartan crease. Se toma un subconjunto de cruces
/// disjuntos por creases y se cuenta sobre él, que es lo que la hace una cota
/// SUPERIOR válida siempre: si dos cruces comparten una crease, una sola podría
/// servirles a los dos y bloquear menos. En los waterbomb del generador no se
/// da el caso —verificado, cero creases compartidas entre cruces— así que ahí la
/// cuenta es exacta.
///
/// # Y está CONFIRMADA por un oráculo independiente
///
/// La cota se calcula contando cruces en el dibujo PLANO. El solver rígido llega
/// al mismo número por un camino que no la conoce —continuación de Newton sobre
/// el cierre esférico— y **acierta los cuatro casos**:
///
/// | patrón        | pliegues | cruces | cota | lo que dobló el solver |
/// |---------------|----------|--------|------|------------------------|
/// | waterbomb 1×1 | 4        | 1      | 2    | **2**                  |
/// | waterbomb 2×2 | 20       | 4      | 12   | **12**                 |
/// | waterbomb 3×3 | 48       | 9      | 30   | **30**                 |
/// | waterbomb 4×4 | 88       | 16     | 56   | **56**                 |
///
/// Que dos cálculos sin nada en común coincidan exactamente cuatro veces dice
/// que la cota no solo es válida: se ALCANZA. El solver no se estaba quedando
/// corto — plegaba todo lo que la geometría permite, y el estirado que queda es
/// el precio de pedirle más.
///
/// **En pasado, y a propósito.** Esa columna se midió con el tope de
/// [`multi_dof_trajectory`] levantado. Hoy no se puede reproducir: la puerta por
/// motivo de ese mismo camino corta en cuanto ve un cruce de rectas —
/// precisamente para no gastar 485 ms en una trayectoria que la guarda va a
/// rechazar—, así que estos patrones salen con `NotSingleDof` antes de llegar a
/// doblar nada. La medida sigue valiendo como confirmación; simplemente no es un
/// test que se pueda escribir contra la API pública.
///
/// # Para qué sirve el número
///
/// Para no prometer lo que no se puede dar. Un waterbomb 3×3 tiene un tope del
/// 62 % de sus pliegues a medio doblar; pedirle el 100 % es pedir que el papel
/// se estire, y eso es exactamente lo que la simulación acaba haciendo (12.7 %
/// de estirado). El aviso que ve quien dibuja puede pasar de «esto no tiene
/// plegado rígido» a decir cuánto.
///
/// Un patrón sin cruces devuelve todos sus pliegues: la cota no dice nada de él.
pub fn intermediate_fold_ceiling(cp: &CreasePattern) -> usize {
    let plegables = cp.creases.iter().filter(|c| c.assignment.is_fold()).count();
    // Subconjunto de cruces que no comparten NINGUNA crease entre sí. Cada uno
    // obliga a dos creases distintas, así que el bloqueo mínimo es `2·|D|` y la
    // cota `pliegues − 2·|D|` no puede quedarse corta.
    let mut tomadas: std::collections::BTreeSet<CreaseId> = std::collections::BTreeSet::new();
    let mut disjuntos = 0usize;
    for v in straight_cross_vertices(cp) {
        let star = cp.vertex_star(v);
        if star.iter().any(|c| tomadas.contains(c)) {
            continue; // comparte con uno ya contado: no suma bloqueo garantizado
        }
        tomadas.extend(star);
        disjuntos += 1;
    }
    plegables.saturating_sub(2 * disjuntos)
}

/// Residuo de cierre de lazo en un vértice interior: `‖M − I‖` donde `M` es el
/// producto ordenado de rotaciones (fold diédrico + sector plano) alrededor del
/// vértice. Público para que los tests verifiquen el invariante duro (=identidad)
/// de forma independiente al solver.
pub fn vertex_loop_closure_residual(cp: &CreasePattern, v: VertexId, fold_angles: &[f64]) -> f64 {
    (loop_matrix(cp, v, fold_angles) - Matrix3::identity()).norm()
}

// ---------------------------------------------------------------------------
// Cierre de lazos (linkage esférico alrededor de cada vértice interior)
// ---------------------------------------------------------------------------

/// Matriz de holonomía del lazo alrededor de `v`: `∏ Rx(ρ_i)·Rz(α_i)` recorriendo
/// las creases incidentes en orden polar (`vertex_star`) con sus sectores
/// (`sector_angles`). Es la identidad si y solo si el vértice cierra rígidamente.
fn loop_matrix(cp: &CreasePattern, v: VertexId, fold_angles: &[f64]) -> Matrix3<f64> {
    let star = cp.vertex_star(v);
    let sectors = cp.sector_angles(v);
    let mut m = Matrix3::identity();
    for (i, &crease) in star.iter().enumerate() {
        m *= rot_x(fold_angles[crease]) * rot_z(sectors[i]);
    }
    m
}

/// Parte antisimétrica de `M` como vector (aproxima el vector de rotación). Es
/// cero exactamente cuando `M` es la identidad en el entorno de continuación.
fn skew_residual(m: &Matrix3<f64>) -> Vector3<f64> {
    Vector3::new(
        0.5 * (m[(2, 1)] - m[(1, 2)]),
        0.5 * (m[(0, 2)] - m[(2, 0)]),
        0.5 * (m[(1, 0)] - m[(0, 1)]),
    )
}

/// Vector de restricciones apiladas: 3 residuos por vértice interior.
///
/// `pub(crate)` para que el proyector de Fase 2.0 (`projection`) reutilice el
/// mismo residuo de cierre de lazos sin reimplementarlo.
pub(crate) fn constraints(
    cp: &CreasePattern,
    interior: &[VertexId],
    fold_angles: &[f64],
) -> DVector<f64> {
    let mut g = DVector::zeros(3 * interior.len());
    for (k, &v) in interior.iter().enumerate() {
        let r = skew_residual(&loop_matrix(cp, v, fold_angles));
        g[3 * k] = r.x;
        g[3 * k + 1] = r.y;
        g[3 * k + 2] = r.z;
    }
    g
}

/// Jacobiano de las restricciones respecto a las creases de `vars`, por
/// diferencias finitas centrales.
///
/// `pub(crate)`: el proyector de Fase 2.0 linealiza el cierre de lazos con este
/// mismo Jacobiano para extraer las direcciones factibles (núcleo).
///
/// # Solo los vértices que la crease toca
///
/// Una crease entra en el lazo de sus DOS extremos y en ningún otro: en las
/// demás filas de su columna la diferencia es `(g − g)/2ε = 0` exacto. Antes se
/// reevaluaban igualmente TODAS las restricciones por cada variable —y
/// `vertex_star` recorre todas las creases en cada llamada—, así que el coste
/// era `p · vértices · creases`: medido con un patrón de la comunidad de 886
/// creases, 795 ms por Jacobiano, y `bar_hinge_solve` monta uno por iteración. Ahora
/// la topología se calcula UNA vez por llamada y cada columna recalcula solo
/// sus vértices, con el MISMO orden de productos: el Jacobiano es idéntico BIT
/// A BIT (lo sujeta `the_jacobian_is_bit_for_bit_the_brute_force_one`), y
/// montarlo baja de 795 ms a 2,5 ms (medido en el mismo proceso, alternando).
pub(crate) fn constraint_jacobian(
    cp: &CreasePattern,
    interior: &[VertexId],
    fold_angles: &[f64],
    vars: &[usize],
) -> DMatrix<f64> {
    let stars: Vec<Vec<CreaseId>> = interior.iter().map(|&v| cp.vertex_star(v)).collect();
    let sectors: Vec<Vec<f64>> = interior.iter().map(|&v| cp.sector_angles(v)).collect();
    // Filas (vértices interiores) en que entra cada crease.
    let mut rows_of: Vec<Vec<usize>> = vec![Vec::new(); cp.creases.len()];
    for (k, star) in stars.iter().enumerate() {
        for &c in star {
            rows_of[c].push(k);
        }
    }
    // `loop_matrix` con la estrella ya calculada: mismo orden de productos.
    let residual_at = |k: usize, fa: &[f64]| {
        let mut m = Matrix3::identity();
        for (i, &c) in stars[k].iter().enumerate() {
            m *= rot_x(fa[c]) * rot_z(sectors[k][i]);
        }
        skew_residual(&m)
    };
    let mut j = DMatrix::zeros(3 * interior.len(), vars.len());
    let mut fa = fold_angles.to_vec();
    for (col, &c) in vars.iter().enumerate() {
        let orig = fa[c];
        for &k in &rows_of[c] {
            fa[c] = orig + FD_EPS;
            let gp = residual_at(k, &fa);
            fa[c] = orig - FD_EPS;
            let gm = residual_at(k, &fa);
            fa[c] = orig;
            j[(3 * k, col)] = (gp.x - gm.x) / (2.0 * FD_EPS);
            j[(3 * k + 1, col)] = (gp.y - gm.y) / (2.0 * FD_EPS);
            j[(3 * k + 2, col)] = (gp.z - gm.z) / (2.0 * FD_EPS);
        }
    }
    j
}

/// Por debajo de este |Rᵢᵢ| la QR con pivoteo no se considera de rango completo
/// y el paso vuelve a la pseudo-inversa. Cuatro órdenes por ENCIMA del umbral
/// de la pseudo-inversa (1e-12): el atajo se toma solo cuando no hay duda.
const QR_FULL_RANK_TOL: f64 = 1e-8;

/// El paso de Newton por QR con pivoteo de columnas, SOLO si es el mismo que el
/// de la pseudo-inversa. `None` si no hay garantía de eso.
///
/// # Por qué da lo mismo
///
/// Con más ecuaciones que incógnitas y J de rango de columna completo, la
/// solución de mínimos cuadrados es ÚNICA: la de la QR y la de la
/// pseudo-inversa son la misma, salvo redondeo. Si J pierde rango (el estado
/// plano es una bifurcación, y ahí degenera) hay infinitas, y la pseudo-inversa
/// elige la de mínima norma: la QR no. Y con menos ecuaciones que incógnitas la
/// solución tampoco es única. En esos dos casos, `None`.
///
/// # Por qué
///
/// Medido con el `dragon_drop` de Lang (J de 1245×846): la SVD densa de
/// nalgebra, 1,6 s por paso; esta QR, 88 ms. `bar_hinge_solve` da decenas de
/// pasos en patrones así.
///
/// # El límite, dicho
///
/// El rango se lee de la diagonal de R. Con pivoteo eso es fiable en la
/// práctica, pero no es una cota: existen matrices (las de Kahan) con min|Rᵢᵢ|
/// holgado y un valor singular diminuto. De ahí el margen de cuatro órdenes de
/// [`QR_FULL_RANK_TOL`] sobre el umbral de la pseudo-inversa.
fn qr_step_if_full_rank(j: &DMatrix<f64>, g: &DVector<f64>) -> Option<DVector<f64>> {
    use faer::linalg::solvers::SolveLstsq;
    let (filas, cols) = (j.nrows(), j.ncols());
    if filas < cols || cols == 0 {
        return None;
    }
    let a = faer::Mat::from_fn(filas, cols, |r, c| j[(r, c)]);
    let qr = a.col_piv_qr();
    let r = qr.R();
    let menor = (0..cols).map(|i| r[(i, i)].abs()).fold(f64::INFINITY, f64::min);
    // NaN también cuenta como «sin garantía».
    if menor.is_nan() || menor <= QR_FULL_RANK_TOL {
        return None;
    }
    let rhs = faer::Mat::from_fn(filas, 1, |r, _| g[r]);
    let x = qr.solve_lstsq(&rhs);
    let paso = DVector::from_fn(cols, |r, _| -x[(r, 0)]);
    paso.iter().all(|v| v.is_finite()).then_some(paso)
}

/// Paso de Newton por mínimos cuadrados: `Δ = −J⁺·g` (pseudo-inversa vía SVD).
///
/// `pub(crate)`: reutilizado por la reproyección de Newton del proyector 2.0.
pub(crate) fn least_squares_step(j: &DMatrix<f64>, g: &DVector<f64>) -> DVector<f64> {
    // Una matriz sin filas o sin columnas hace PANIC en el SVD de nalgebra, y en
    // wasm un panic aborta el módulo entero. El paso de Newton de un sistema
    // vacío es el vector nulo; eso sí está definido.
    if j.nrows() == 0 || j.ncols() == 0 {
        return DVector::zeros(j.ncols());
    }
    // El atajo, cuando da EXACTAMENTE la misma solución (salvo redondeo).
    if let Some(paso) = qr_step_if_full_rank(j, g) {
        return paso;
    }
    let svd = j.clone().svd(true, true);
    match svd.pseudo_inverse(1e-12) {
        Ok(pinv) => -(pinv * g),
        Err(_) => DVector::zeros(j.ncols()),
    }
}

/// Recorre el plegado HACIA ATRÁS: del estado plegado que el dibujo declara
/// hasta el plano.
///
/// # Por qué al revés
///
/// Porque los dos extremos son puntos de bifurcación —a 0 y a ±π los paneles
/// son coplanares y el Jacobiano degenera— pero **no son igual de ambiguos**.
///
/// Saliendo del plano hay que adivinar cuál de las ramas es la del dibujo, y ahí
/// es donde el solver se iba al pliegue simple: mover dos creases es un
/// movimiento rígido tan legítimo como mover el papel entero.
///
/// Saliendo del PLEGADO no hay nada que adivinar. Todas las creases están en su
/// objetivo y todas tienen que abrirse; la dirección deseada es «−1 en todas», y
/// la rama del pliegue simple —que dejaría la mayoría quietas— tiene una
/// participación mínima y pierde sin discusión.
///
/// El precio es que hay que empezar sabiendo que el estado plegado CIERRA, y eso
/// se comprueba antes: si no cierra, este camino no existe y se vuelve al de
/// siempre.
fn backward_trajectory(
    cp: &CreasePattern,
    interior: &[VertexId],
    fold_creases: &[usize],
    n_creases: usize,
    config: &BarHingeConfig,
    go: &Go,
) -> Option<Vec<Vec<f64>>> {
    if !go.ok() {
        return None;
    }
    // El estado plegado que el dibujo declara.
    let mut plegado = vec![0.0; n_creases];
    for &c in fold_creases {
        plegado[c] = cp.creases[c].target_fold_angle;
    }
    // ¿Cierra? Si no, no hay nada que recorrer hacia atrás.
    if constraints(cp, interior, &plegado).norm() > FOLDED_CLOSURE_TOL {
        return None;
    }

    // Dirección de salida: TODAS las creases abriéndose.
    let deseo: Vec<f64> =
        fold_creases.iter().map(|&c| -branch_sign(cp.creases[c].target_fold_angle)).collect();
    let modo = second_order_branch(cp, interior, fold_creases, &plegado, &deseo, go)
        // Sin bifurcación en este extremo, la dirección deseada vale tal cual.
        .unwrap_or_else(|| deseo.clone());
    if go.cancelled() {
        return None;
    }

    // Conductora: la de mayor amplitud en ese modo.
    let (idx_drv, _) =
        modo.iter().enumerate().max_by(|a, b| a.1.abs().partial_cmp(&b.1.abs()).unwrap())?;
    let driver = fold_creases[idx_drv];
    let inicio = plegado[driver];
    if inicio == 0.0 {
        return None;
    }
    let libres: Vec<usize> = fold_creases.iter().copied().filter(|&c| c != driver).collect();

    let n = config.continuation_steps.max(1);
    let tol = config.newton_tolerance;
    let mut x = plegado.clone();
    // Primer empujón fuera de la degeneración, siguiendo el modo.
    let escala = (inicio / n as f64) / modo[idx_drv];
    for (i, &c) in fold_creases.iter().enumerate() {
        x[c] -= escala * modo[i];
    }

    let mut recorrido = Vec::with_capacity(n + 1);
    recorrido.push(plegado.clone());
    for k in 1..=n {
        x[driver] = inicio * (1.0 - k as f64 / n as f64);
        let mut ok = false;
        for _ in 0..config.max_newton_iterations.max(1) {
            if !go.ok() {
                return None;
            }
            let g = constraints(cp, interior, &x);
            if g.norm() < tol {
                ok = true;
                break;
            }
            let j = constraint_jacobian(cp, interior, &x, &libres);
            let d = least_squares_step(&j, &g);
            if !d.iter().all(|v| v.is_finite()) {
                break;
            }
            for (i, &c) in libres.iter().enumerate() {
                x[c] += d[i];
            }
        }
        if !ok {
            return None; // el camino hacia atrás se pierde: que decida el de ida
        }
        recorrido.push(x.clone());
    }
    // Se devuelve en el sentido natural: del plano al plegado.
    recorrido.reverse();
    Some(recorrido)
}

/// # Cuándo se activa este camino, que hoy es CASI NUNCA
///
/// Exige que el estado plegado declarado CIERRE, y `physics::rigid_trajectory`
/// pide el plegado a `0.99·π`, no a `π`. Ahí no cierra: medido sobre el
/// waterbomb, el residuo pasa de `3.5e-16` en `π` a `8.9e-2` en `0.99·π`. Así
/// que por el camino del visor esto devuelve `None` y quien resuelve la
/// ambigüedad de rama es [`second_order_branch`] en la ida.
///
/// Se conserva porque sigue siendo el camino BUENO cuando se puede tomar —
/// saliendo del plegado no hay rama que adivinar— y porque un CP que declare sus
/// objetivos en `±π` exactos lo activa.
///
/// El tope de `0.99·π` no es un descuido: con `π` el estado plegado cierra y este
/// camino se activa también para los patrones de un vértice, que ya iban bien, y
/// su isometría empeora de `1e-6` a `9e-5` porque la continuación hacia atrás no
/// aterriza exactamente en el plano.
///
/// Residuo por debajo del cual el estado plegado declarado se da por CERRADO.
/// Medido sobre los Miura de prueba: cierra con 3e-16 a 5e-16, así que el umbral
/// solo tiene que separar eso del `1e-1` que da un estado que no cierra.
const FOLDED_CLOSURE_TOL: f64 = 1e-9;

/// Paso de las diferencias finitas del término CUADRÁTICO. Más grande que
/// [`FD_EPS`] a propósito: una segunda derivada por diferencias divide por `ε²`,
/// así que con `1e-7` el ruido de redondeo se amplificaría por `1e14`.
const SECOND_ORDER_EPS: f64 = 1e-3;

/// Residuo por debajo del cual una dirección se acepta como RAMA de verdad.
///
/// Holgado a propósito: el término cuadrático se calcula por diferencias
/// finitas y arrastra el error de dividir por `ε²`. Medido en un Miura 2×2, las
/// ramas de verdad salen con residuo `3.7e-5` y el resto del círculo está entre
/// `4.6e-3` y `1.8e-1` — dos órdenes de magnitud de hueco, así que el umbral no
/// es delicado.
const SECOND_ORDER_TOL: f64 = 1e-3;

/// Cuántas direcciones se prueban en abanico al buscar ramas. Ver los arranques
/// múltiples de [`second_order_branch`].
const BRANCH_FAN: usize = 64;

/// Direcciones de RAMA en la bifurcación plana: las del núcleo que además
/// satisfacen la condición de SEGUNDO orden.
///
/// # Por qué el núcleo no basta (BUG-001)
///
/// El estado plano es un punto de bifurcación: `J` es singular y su núcleo tiene
/// varias dimensiones. Pero **no toda dirección del núcleo es una rama**. Una
/// rama es una curva `x(t) = x₀ + t·v + t²/2·w + …` que cumple `g(x(t)) = 0`
/// para todo `t`, y desarrollando:
///
/// - orden 1: `J·v = 0`, o sea `v` en el núcleo — lo que ya se pedía;
/// - orden 2: `J·w + Q(v,v) = 0`, que solo tiene solución en `w` si `Q(v,v)`
///   cae en el RANGO de `J`.
///
/// Esa segunda es la que faltaba, y es la que descarta las direcciones del
/// núcleo que no llevan a ninguna parte. Se escribe pidiendo que `Q(v,v)` sea
/// ortogonal al núcleo por la IZQUIERDA: `uᵀ·Q(v,v) = 0` para cada `u` con
/// `uᵀ·J = 0`.
///
/// # Qué se resuelve
///
/// Con `v = Σ cᵢ·nᵢ` sobre la base del núcleo, esas condiciones son un sistema
/// de ecuaciones CUADRÁTICAS en `c`. Se busca la solución de norma uno más
/// parecida a la intención del dibujo, arrancando de la proyección de esa
/// intención sobre el núcleo: entre las ramas reales, la que el usuario dibujó.
///
/// Devuelve `None` si el núcleo tiene dimensión < 2 (no hay bifurcación que
/// resolver) o si no se encuentra una dirección que cumpla la condición.
fn second_order_branch(
    cp: &CreasePattern,
    interior: &[VertexId],
    fold_creases: &[usize],
    base_point: &[f64],
    deseo: &[f64],
    go: &Go,
) -> Option<Vec<f64>> {
    if !go.ok() {
        return None;
    }
    let p = fold_creases.len();
    let plano = base_point.to_vec();
    let j0 = constraint_jacobian(cp, interior, &plano, fold_creases);
    if j0.nrows() == 0 || j0.ncols() == 0 {
        return None;
    }
    let svd = j0.clone().svd(true, true);
    let mayor = svd.singular_values.iter().cloned().fold(0.0_f64, f64::max);
    if mayor <= 0.0 {
        return None;
    }
    let corte = RANK_TOL * mayor;

    // Núcleo por la DERECHA: direcciones `v` con `J·v = 0`. Se saca del Gram
    // porque el SVD fino de `J` no expone las columnas sobrantes cuando hay más
    // pliegues que ecuaciones.
    if !go.ok() {
        return None;
    }
    let gram = j0.transpose() * &j0;
    let svd_g = gram.svd(true, true);
    let vt = svd_g.v_t.as_ref()?;
    let base: Vec<Vec<f64>> = (0..p)
        .filter(|&r| svd_g.singular_values[r].sqrt() <= corte)
        .map(|r| (0..p).map(|k| vt[(r, k)]).collect())
        .collect();
    let k = base.len();
    if k < 2 {
        return None; // sin bifurcación: la rama es única y ya la da el núcleo
    }

    // Núcleo por la IZQUIERDA: vectores `u` con `uᵀ·J = 0`.
    let u = svd.u.as_ref()?;
    let izquierda: Vec<Vec<f64>> = (0..svd.singular_values.len())
        .filter(|&r| svd.singular_values[r] <= corte)
        .map(|r| (0..j0.nrows()).map(|i| u[(i, r)]).collect())
        .collect();
    if izquierda.is_empty() {
        return None; // `J` tiene rango de filas completo: nada que imponer
    }

    // Forma cuadrática `Q(a,b)` por diferencias finitas de segundo orden. En el
    // plano `g(x₀) = 0`, así que el término constante se cae.
    let eval = |dir: &[f64], t: f64| -> DVector<f64> {
        let mut x = plano.clone();
        for (idx, &c) in fold_creases.iter().enumerate() {
            x[c] += t * dir[idx];
        }
        constraints(cp, interior, &x)
    };
    let e = SECOND_ORDER_EPS;
    // `g` en el punto base es cero (es un estado que cierra), así que el término
    // constante se cae igual que en el plano.
    let q = |a: &[f64], b: &[f64]| -> DVector<f64> {
        let suma: Vec<f64> = (0..p).map(|i| a[i] + b[i]).collect();
        (eval(&suma, e) - eval(a, e) - eval(b, e)) / (e * e)
    };

    // `qij[i][j] = Q(nᵢ, nⱼ)` proyectado sobre cada `u`: los coeficientes del
    // sistema cuadrático.
    let mut coef = vec![vec![vec![0.0_f64; k]; k]; izquierda.len()];
    for i in 0..k {
        if !go.ok() {
            return None;
        }
        for j in i..k {
            let qij = q(&base[i], &base[j]);
            for (a, uv) in izquierda.iter().enumerate() {
                let val: f64 = (0..qij.len()).map(|r| uv[r] * qij[r]).sum();
                coef[a][i][j] = val;
                coef[a][j][i] = val;
            }
        }
    }
    // Residuo de la condición de segundo orden para unos coeficientes `c`.
    let residuo = |c: &[f64]| -> f64 {
        coef.iter()
            .map(|m| {
                let v: f64 =
                    (0..k).map(|i| (0..k).map(|j| m[i][j] * c[i] * c[j]).sum::<f64>()).sum();
                v * v
            })
            .sum::<f64>()
    };

    // Un descenso sobre la esfera unidad desde un arranque dado. Gradiente
    // numérico y paso con retroceso: el problema es pequeño y la superficie,
    // suave.
    let desciende = |inicio: &[f64]| -> Option<(Vec<f64>, f64)> {
        let mut c = inicio.to_vec();
        normaliza(&mut c)?;
        let mut r = residuo(&c);
        let mut paso = 0.5_f64;
        for _ in 0..200 {
            if r <= 1e-12 || !go.ok() {
                break;
            }
            let h = 1e-6;
            let grad: Vec<f64> = (0..k)
                .map(|i| {
                    let mut cc = c.clone();
                    cc[i] += h;
                    (residuo(&cc) - r) / h
                })
                .collect();
            let gn: f64 = grad.iter().map(|x| x * x).sum::<f64>().sqrt();
            if gn <= 0.0 || !gn.is_finite() {
                break;
            }
            let mut avanzo = false;
            for _ in 0..30 {
                let mut cc: Vec<f64> = (0..k).map(|i| c[i] - paso * grad[i] / gn).collect();
                if normaliza(&mut cc).is_none() {
                    break;
                }
                let rr = residuo(&cc);
                if rr < r {
                    c = cc;
                    r = rr;
                    avanzo = true;
                    break;
                }
                paso *= 0.5;
            }
            if !avanzo {
                break;
            }
        }
        Some((c, r))
    };

    // ARRANQUES MÚLTIPLES, y esta es la parte que no se puede recortar.
    //
    // La condición de segundo orden tiene VARIAS soluciones —una por rama— y
    // cada una tiene su cuenca. Arrancando solo desde la intención proyectada se
    // cae siempre en la misma, y resulta ser la del pliegue simple: barriendo el
    // círculo entero en un Miura 2×2, los dos mínimos están a 70° y a 160°, con
    // residuo idéntico (3.7e-5), y solo el segundo dobla los cuatro pliegues.
    //
    // Así que se prueban muchos arranques, se recogen TODAS las ramas que
    // cumplen la condición y se elige entre ellas por parecido con el dibujo.
    let mut arranques: Vec<Vec<f64>> = Vec::new();
    arranques.push(base.iter().map(|n| (0..p).map(|i| n[i] * deseo[i]).sum::<f64>()).collect());
    for a in 0..k {
        let mut e = vec![0.0; k];
        e[a] = 1.0;
        arranques.push(e.clone());
        for b in (a + 1)..k {
            for s in [1.0, -1.0] {
                let mut m = vec![0.0; k];
                m[a] = 1.0;
                m[b] = s;
                arranques.push(m);
            }
        }
    }
    // Y un abanico por TODO el núcleo, no solo por el plano de los dos primeros
    // ejes: con cuatro dimensiones —que es lo que tiene un Miura 3×3— quedarse
    // en un plano deja ramas sin visitar. Direcciones deterministas de un
    // generador congruencial simple, para que el resultado sea reproducible.
    let mut semilla_rng: u64 = 0x9E3779B97F4A7C15;
    for _ in 0..BRANCH_FAN {
        let mut m = vec![0.0; k];
        for x in m.iter_mut() {
            semilla_rng =
                semilla_rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *x = ((semilla_rng >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0;
        }
        arranques.push(m);
    }

    let mut mejor: Option<(Vec<f64>, f64)> = None;
    for a in &arranques {
        // Un candidato de rama es una pieza cara (hasta 200 descensos de gradiente).
        if !go.ok() {
            return None;
        }
        let Some((c, r)) = desciende(a) else { continue };
        if r > SECOND_ORDER_TOL {
            continue;
        }
        // La dirección de esta rama, orientada hacia la intención.
        let mut v: Vec<f64> = (0..p).map(|i| (0..k).map(|x| c[x] * base[x][i]).sum()).collect();
        if (0..p).map(|i| v[i] * deseo[i]).sum::<f64>() < 0.0 {
            for x in v.iter_mut() {
                *x = -*x;
            }
        }
        // PARTICIPACIÓN: cuántos pliegues se mueven de verdad en esta rama.
        //
        // Y no el parecido con los signos declarados, que era lo primero que
        // probé y elige mal. La razón está medida: cualquier vector del núcleo
        // tiene iguales las componentes de los dos tramos que se juntan en un
        // vértice, mientras que el dibujo los pide OPUESTOS (es el 3:1 de
        // Maekawa, que habla del estado final y no de la dirección de salida).
        // Así que la rama del patrón discrepa siempre en alguna componente y el
        // coseno la penaliza justo por lo que la hace buena.
        //
        // Lo que de verdad separa la rama del patrón de la del pliegue simple es
        // que en la primera se mueve TODO el papel y en la segunda solo un
        // corte. La razón de participación mide eso: vale 1 si todas las
        // componentes tienen la misma magnitud y `1/p` si solo se mueve una.
        // El desempate, ese sí, por parecido con el dibujo.
        let suma: f64 = v.iter().map(|x| x.abs()).sum();
        let cuad: f64 = v.iter().map(|x| x * x).sum();
        if cuad <= 0.0 {
            continue;
        }
        let participacion = suma * suma / (p as f64 * cuad);
        // CONCORDANCIA: qué fracción del movimiento va en el sentido dibujado,
        // pesada por cuánto se mueve cada pliegue. Un pliegue que casi no se
        // mueve no debe puntuar ni a favor ni en contra.
        let concordancia: f64 = if suma > 0.0 {
            (0..p).filter(|&i| v[i].signum() == deseo[i].signum()).map(|i| v[i].abs()).sum::<f64>()
                / suma
        } else {
            0.0
        };
        // La PARTICIPACIÓN manda y la concordancia solo desempata.
        //
        // Multiplicar las dos, que fue lo primero que hice, devuelve el solver a
        // la rama del pliegue simple: esa mueve dos creases y las dos en su
        // sentido, así que su concordancia es 1 y el producto la salva. Lo que
        // hay que elegir es la rama que mueve el papel ENTERO; entre varias que
        // lo hagan, la que mejor respete el dibujo.
        let parecido = participacion + 1e-3 * concordancia;
        if mejor.as_ref().is_none_or(|(_, m)| parecido > *m) {
            mejor = Some((v, parecido));
        }
    }
    mejor.map(|(v, _)| v)
}

/// Normaliza en sitio; `None` si el vector es nulo o no finito.
///
/// (Aquí colgaba un bloque enorme titulado «Lo que esta rama todavía NO da» que
/// hablaba de [`second_order_branch`] y no de esta función. Estaba además
/// obsoleto: decía que la rama pliega la mitad justa de las creases en contra
/// del dibujo —2 de 4, 6 de 12, 12 de 24— y hoy los tres Miura del generador
/// salen con CERO en contra. Lo vigente está en la cabecera de
/// `bar_hinge_solve` y fijado por `editor-core/tests/branch_test.rs`.
///
/// Lo que sí conserva valor de aquel bloque, porque volvió a morderme al
/// escribir el test: esos números aparecen igualitos con un Miura cuya
/// asignación alterna los tramos verticales por FILA en vez de por COLUMNA. Si
/// vuelven a salir, sospecha del patrón antes que del solver.)
fn normaliza(v: &mut [f64]) -> Option<()> {
    let n: f64 = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if !n.is_finite() || n <= 1e-30 {
        return None;
    }
    for x in v.iter_mut() {
        *x /= n;
    }
    Some(())
}

/// Recorrido de plegado para mecanismos de VARIOS grados de libertad.
///
/// # Por qué hace falta otro camino
///
/// El de 1 GDL elige una crease CONDUCTORA y la lleva de 0 a su objetivo; las
/// demás quedan determinadas, porque con un solo grado de libertad fijar uno los
/// fija todos. Con más de uno eso deja de ser cierto: quedan direcciones libres,
/// y el solver tiene que elegir por cuál va.
///
/// Y aquí sí hay con qué elegir: el dibujo declara un objetivo POR CREASE. Así
/// que en vez de conducir una, se conducen TODAS a la vez hacia
/// `t · objetivo`, y la libertad que sobra se gasta en acercarse a eso.
///
/// # Cómo
///
/// Cada paso resuelve dos cosas de golpe:
///
/// - la componente NORMAL `−J⁺g` devuelve el estado a la variedad de
///   restricciones, que es lo que lo hace un plegado válido;
/// - la TANGENCIAL `(I − J⁺J)(deseado − x)` se mueve DENTRO de la variedad hacia
///   lo que el dibujo pide, y es la que gasta los grados de libertad sobrantes.
///
/// Con un solo grado de libertad la tangencial no tiene casi dónde moverse y
/// este camino degenera en el otro — por eso no se usa ahí, donde el de la
/// conductora está certificado.
///
/// # Lo que NO promete
///
/// Que se alcancen los objetivos. Son `p` condiciones sobre un espacio de `dof`
/// dimensiones y casi nunca son compatibles; lo que se obtiene es el plegado
/// VÁLIDO más parecido al dibujado. Eso sí es exactamente lo que hace falta:
/// isométrico por construcción, que es lo que la física no consigue.
fn multi_dof_trajectory(
    cp: &CreasePattern,
    interior: &[VertexId],
    fold_creases: &[usize],
    n_creases: usize,
    config: &BarHingeConfig,
    go: &Go,
) -> Option<Vec<Vec<f64>>> {
    let p = fold_creases.len();
    if p == 0 || !go.ok() {
        return None;
    }
    // PUERTA POR MOTIVO, antes que por tamaño.
    //
    // Un patrón con CRUCES DE RECTAS no tiene plegado rígido que activar todas
    // sus creases: por ahí solo sale el pliegue simple (medido en
    // [`straight_cross_vertices`]). Este bucle lo va a descubrir gastando el
    // presupuesto entero, y `physics::rigid_trajectory` va a rechazar el
    // resultado igual. Preguntarlo primero cuesta un recorrido de vértices.
    //
    // Lo MEDIDO sobre los waterbomb del editor, en release nativo — el tiempo
    // que se tiraba y lo que salía de tirarlo:
    //
    // | patrón | cruces | coste  | doblados | veredicto de la guarda |
    // |--------|--------|--------|----------|------------------------|
    // | 2×2    | 4      | 54 ms  | 12 de 20 | rechazado              |
    // | 3×3    | 9      | 485 ms | 30 de 48 | rechazado              |
    // | 4×4    | 16     | 2279 ms| 56 de 88 | rechazado              |
    //
    // Ninguno llega al 80 % que la guarda exige, y no por falta de presupuesto:
    // los cruces fijan esas creases. Con la puerta puesta, los tres salen en
    // 0 ms con el mismo resultado.
    if !straight_cross_vertices(cp).is_empty() {
        return None;
    }

    // TOPE DE COSTE, y sobre la magnitud que de verdad lo gobierna.
    //
    // Este bucle hace `continuation_steps × max_newton_iterations` iteraciones y
    // cada una calcula un Jacobiano `3·vi × p` por diferencias finitas (2·p
    // evaluaciones del cierre) y su SVD. O sea que el coste va con **p × vi**,
    // no con `p` a secas.
    //
    // Antes el tope era `p > 24`, y esa diferencia no es académica: un acordeón
    // de 29 pliegues tiene CERO vértices interiores —su Jacobiano no tiene
    // filas, resolverlo cuesta 1 ms y pliega 29 de 29— y el tope por tamaño lo
    // rechazaba con `NotSingleDof { detected: 29 }`. Se castigaba por grande a un
    // patrón cuyo coste es literalmente nulo.
    //
    // Medido, `p × vi` contra el tiempo:
    //
    // | patrón           | p  | vi | p×vi | coste   |
    // |------------------|----|----|------|---------|
    // | acordeón 30/8/40 | 29 | 0  | 0    | 1 ms    |
    // | tree_star 8      | 14 | 1  | 14   | 52 ms   |
    // | waterbomb 2×2    | 20 | 5  | 100  | 54 ms   |
    // | waterbomb 3×3    | 48 | 13 | 624  | 485 ms  |
    // | waterbomb 4×4    | 88 | 25 | 2200 | 2279 ms |
    //
    // El presupuesto queda en 250, que acota el coste nativo a unos 200 ms. Es
    // holgado para todo lo que hoy se aprovecha —el mayor de los aceptados por
    // este camino es un tree_star con 14— y sigue siendo la red que impedía que
    // wasm abortara con «memory access out of bounds». Con la puerta por motivo
    // delante, además, ya casi nunca es esto lo que corta.
    if p * interior.len() > MULTI_DOF_MAX_JACOBIAN {
        return None;
    }
    let objetivo: Vec<f64> = fold_creases
        .iter()
        .map(|&c| {
            let t = cp.creases[c].target_fold_angle;
            if t != 0.0 {
                t
            } else {
                branch_sign(t) * std::f64::consts::FRAC_PI_2
            }
        })
        .collect();

    let n = config.continuation_steps.max(1);
    let tol = config.newton_tolerance;
    let mut x = vec![0.0; n_creases];
    let mut recorrido = Vec::with_capacity(n + 1);
    recorrido.push(x.clone());

    for k in 1..=n {
        let t = k as f64 / n as f64;
        for _ in 0..config.max_newton_iterations.max(1) {
            if !go.ok() {
                return None;
            }
            let g = constraints(cp, interior, &x);
            let j = constraint_jacobian(cp, interior, &x, fold_creases);
            // UN SOLO SVD por iteración: la pseudoinversa sirve para las dos
            // aportaciones. Calcularlo dos veces —una en `least_squares_step` y
            // otra en `kernel_component`— duplicaba el coste del bucle más caro
            // del solver, y este bucle corre 100 pasos por 50 iteraciones.
            let deseo =
                DVector::from_iterator(p, (0..p).map(|i| t * objetivo[i] - x[fold_creases[i]]));
            // Matriz VACÍA = sin restricciones que imponer. Pasa de verdad: un
            // acordeón no tiene vértices interiores, así que su Jacobiano tiene
            // cero filas. Y hay que atajarlo aquí porque el SVD de nalgebra hace
            // PANIC con una matriz vacía, y en wasm un panic aborta el módulo
            // entero — la aplicación se cae. Sin lazos que cerrar, todo
            // movimiento hacia el objetivo es admisible.
            let delta = if j.nrows() == 0 || j.ncols() == 0 {
                deseo.clone()
            } else {
                let Ok(pinv) = j.clone().svd(true, true).pseudo_inverse(1e-12) else {
                    return None;
                };
                let normal = -(&pinv * &g);
                let tangencial = &deseo - &pinv * (&j * &deseo);
                normal + tangencial
            };
            if !delta.iter().all(|v| v.is_finite()) {
                return None;
            }
            let norma = delta.iter().fold(0.0_f64, |a, v| a + v * v).sqrt();
            if g.norm() < tol && norma < MULTI_DOF_SETTLE {
                break;
            }
            // Paso acotado, por la misma razón que en la semilla: sin tope,
            // Newton se va a ángulos absurdos que las rotaciones aceptan por
            // periodicidad y donde el Jacobiano numérico es ruido.
            let escala = if norma > SEED_STEP_LIMIT { SEED_STEP_LIMIT / norma } else { 1.0 };
            for (i, &c) in fold_creases.iter().enumerate() {
                x[c] += delta[i] * escala;
            }
        }
        if constraints(cp, interior, &x).norm() > MULTI_DOF_CLOSURE {
            return None; // el paso no cierra: no hay recorrido que ofrecer
        }
        recorrido.push(x.clone());
    }
    Some(recorrido)
}

/// Tope de TAMAÑO DEL JACOBIANO (`creases plegables × vértices interiores`) para
/// intentar el camino de varios GDL.
///
/// Sustituye a un tope por número de creases a secas, que castigaba por grande a
/// un acordeón de 29 pliegues cuyo Jacobiano no tiene ni una fila. Ver
/// [`multi_dof_trajectory`] para las medidas.
const MULTI_DOF_MAX_JACOBIAN: usize = 250;

/// Cuándo se da por asentado un paso del recorrido de varios GDL: cuando el
/// movimiento hacia el objetivo se agota, no cuando se alcanza (casi nunca se
/// alcanza, ver [`multi_dof_trajectory`]).
const MULTI_DOF_SETTLE: f64 = 1e-9;

/// Residuo de cierre máximo que se acepta en un paso del recorrido de varios
/// GDL. Más holgado que la tolerancia de Newton porque aquí el paso no persigue
/// solo cerrar, sino cerrar Y acercarse al dibujo.
const MULTI_DOF_CLOSURE: f64 = 1e-8;

fn branch_sign(target: f64) -> f64 {
    if target > 0.0 {
        1.0
    } else if target < 0.0 {
        -1.0
    } else {
        1.0
    }
}

fn rot_x(a: f64) -> Matrix3<f64> {
    let (s, c) = a.sin_cos();
    Matrix3::new(1.0, 0.0, 0.0, 0.0, c, -s, 0.0, s, c)
}

fn rot_z(a: f64) -> Matrix3<f64> {
    let (s, c) = a.sin_cos();
    Matrix3::new(c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0)
}

// ---------------------------------------------------------------------------
// Reconstrucción de posiciones 3D (BFS sobre el grafo de caras)
// ---------------------------------------------------------------------------

fn build_frame(cp: &CreasePattern, fold_angles: &[f64]) -> FoldFrame {
    FoldFrame {
        state: FoldState { fold_angles: fold_angles.to_vec() },
        positions: reconstruct_positions(cp, fold_angles),
    }
}

/// Recorre el grafo de adyacencia de caras (BFS desde la cara 0) aplicando la
/// rotación diédrica de cada crease compartida. Cada cara se coloca por un
/// isometría rígida, por lo que las longitudes de barra se conservan por
/// construcción; el cierre de lazos (resuelto por Newton) garantiza que los
/// vértices compartidos por caras no arbóreas coincidan.
///
/// `pub`: reconstrucción pública `FoldState → posiciones 3D`. El proyector de
/// Fase 2.0 la usa para el Jacobiano de posición del vértice arrastrado y el
/// barrido Möller; el cliente de Fase 2 la necesita para renderizar cualquier
/// estado plegado, y los tests para verificar la conservación de longitudes de
/// barra (garantizada por construcción: cada cara se coloca por una isometría).
pub fn reconstruct_positions(cp: &CreasePattern, fold_angles: &[f64]) -> Vec<Point3<f64>> {
    let n_faces = cp.faces.len();

    // Caras incidentes a cada crease (comparten sus dos extremos como arista).
    let mut crease_faces: Vec<Vec<usize>> = vec![Vec::new(); cp.creases.len()];
    for (fi, face) in cp.faces.iter().enumerate() {
        for (ci, cr) in cp.creases.iter().enumerate() {
            if face.vertices.contains(&cr.v0) && face.vertices.contains(&cr.v1) {
                crease_faces[ci].push(fi);
            }
        }
    }

    // Isometría por cara: p ↦ R·p + t (sobre coordenadas de papel con z = 0).
    let mut rot: Vec<Option<Matrix3<f64>>> = vec![None; n_faces];
    let mut trans: Vec<Option<Vector3<f64>>> = vec![None; n_faces];
    let mut positions: Vec<Option<Point3<f64>>> = vec![None; cp.vertices.len()];

    if n_faces == 0 {
        return cp.vertices.iter().map(|v| Point3::new(v.position.x, v.position.y, 0.0)).collect();
    }

    let mut queue = VecDeque::new();
    rot[0] = Some(Matrix3::identity());
    trans[0] = Some(Vector3::zeros());
    place_face(cp, 0, &Matrix3::identity(), &Vector3::zeros(), &mut positions);
    queue.push_back(0);

    while let Some(fa) = queue.pop_front() {
        let ra = rot[fa].unwrap();
        let ta = trans[fa].unwrap();
        for (ci, cr) in cp.creases.iter().enumerate() {
            let is_edge_of_fa =
                cp.faces[fa].vertices.contains(&cr.v0) && cp.faces[fa].vertices.contains(&cr.v1);
            if !is_edge_of_fa {
                continue;
            }
            for &fb in &crease_faces[ci] {
                if fb == fa || rot[fb].is_some() {
                    continue;
                }
                // Eje de plegado = posición 3D actual de la crease compartida.
                let q0 = paper_point(cp, cr.v0);
                let q1 = paper_point(cp, cr.v1);
                let a0 = ra * q0 + ta;
                let a1 = ra * q1 + ta;
                let axis = a1 - a0;
                // El signo del ángulo aplicado depende del LADO (en coordenadas
                // de papel, invariante) en que queda la cara hija respecto a la
                // crease dirigida v0→v1: izquierda ⇒ +ρ, derecha ⇒ −ρ. Se toma
                // el vértice de la hija con mayor brazo para robustez numérica.
                let u = cp.vertices[cr.v1].position - cp.vertices[cr.v0].position;
                let side = cp.faces[fb]
                    .vertices
                    .iter()
                    .filter(|&&w| w != cr.v0 && w != cr.v1)
                    .map(|&w| {
                        let d = cp.vertices[w].position - cp.vertices[cr.v0].position;
                        u.x * d.y - u.y * d.x
                    })
                    .max_by(|a, b| a.abs().partial_cmp(&b.abs()).unwrap())
                    .unwrap_or(1.0)
                    .signum();
                let fold = if axis.norm() > 1e-12 {
                    *Rotation3::from_axis_angle(&Unit::new_normalize(axis), side * fold_angles[ci])
                        .matrix()
                } else {
                    Matrix3::identity()
                };
                // Compone la rotación diédrica con la isometría de la cara padre.
                let rb = fold * ra;
                let tb = fold * (ta - a0) + a0;
                rot[fb] = Some(rb);
                trans[fb] = Some(tb);
                place_face(cp, fb, &rb, &tb, &mut positions);
                queue.push_back(fb);
            }
        }
    }

    // Vértices no alcanzados (aislados): se dejan en su posición plana.
    positions
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            p.unwrap_or_else(|| {
                Point3::new(cp.vertices[i].position.x, cp.vertices[i].position.y, 0.0)
            })
        })
        .collect()
}

/// Coordenada de papel del vértice `v` embebida en 3D (z = 0).
fn paper_point(cp: &CreasePattern, v: VertexId) -> Vector3<f64> {
    Vector3::new(cp.vertices[v].position.x, cp.vertices[v].position.y, 0.0)
}

/// Fija la posición 3D de los vértices de una cara (la primera colocación gana,
/// de modo que cada vértice tiene una única posición y las barras compartidas
/// conservan longitud).
fn place_face(
    cp: &CreasePattern,
    fi: usize,
    r: &Matrix3<f64>,
    t: &Vector3<f64>,
    positions: &mut [Option<Point3<f64>>],
) {
    for &vi in &cp.faces[fi].vertices {
        if positions[vi].is_none() {
            let p = r * paper_point(cp, vi) + t;
            positions[vi] = Some(Point3::from(p));
        }
    }
}

mod sparse_route;

#[cfg(test)]
#[path = "bar_hinge_cost_bench.rs"]
mod cost_bench;

#[cfg(test)]
mod tests {
    use super::*;

    /// El Jacobiano de SIEMPRE, por fuerza bruta: por cada variable reevalúa
    /// TODAS las restricciones. Se conserva aquí como REFERENCIA del de
    /// producción, que tiene que dar exactamente lo mismo.
    fn jacobiano_de_referencia(
        cp: &CreasePattern,
        interior: &[VertexId],
        fold_angles: &[f64],
        vars: &[usize],
    ) -> DMatrix<f64> {
        let rows = 3 * interior.len();
        let mut j = DMatrix::zeros(rows, vars.len());
        let mut fa = fold_angles.to_vec();
        for (col, &c) in vars.iter().enumerate() {
            let orig = fa[c];
            fa[c] = orig + FD_EPS;
            let gp = constraints(cp, interior, &fa);
            fa[c] = orig - FD_EPS;
            let gm = constraints(cp, interior, &fa);
            fa[c] = orig;
            let d = (gp - gm) / (2.0 * FD_EPS);
            for r in 0..rows {
                j[(r, col)] = d[r];
            }
        }
        j
    }

    /// El paso de SIEMPRE: pseudo-inversa por SVD con el umbral 1e-12.
    fn paso_svd(j: &DMatrix<f64>, g: &DVector<f64>) -> DVector<f64> {
        -(j.clone().svd(true, true).pseudo_inverse(1e-12).unwrap() * g)
    }

    fn dif_rel(a: &DVector<f64>, b: &DVector<f64>) -> f64 {
        (a - b).norm() / b.norm().max(1e-300)
    }

    /// GARANTIZA: con J de RANGO COMPLETO (más ecuaciones que incógnitas), la
    /// QR con pivoteo da el MISMO paso que la pseudo-inversa: la solución de
    /// mínimos cuadrados es única, así que solo puede diferir en redondeo.
    #[test]
    fn with_full_column_rank_the_qr_step_is_the_pseudo_inverse_one() {
        // Alta y de rango completo, con escalas mezcladas.
        let j = DMatrix::from_fn(40, 25, |r, c| {
            let x = ((r * 31 + c * 17) % 97) as f64 / 97.0 - 0.5;
            if r == c {
                x + 3.0
            } else {
                x * 10f64.powi((c % 3) as i32 - 1)
            }
        });
        let g = DVector::from_fn(40, |r, _| (r as f64 * 0.37).sin());
        let qr = qr_step_if_full_rank(&j, &g).expect("rango completo: va por QR");
        assert!(dif_rel(&qr, &paso_svd(&j, &g)) < 1e-10, "{}", dif_rel(&qr, &paso_svd(&j, &g)));

        // Y en un patrón de verdad: el Miura 3×3 en la semilla del solver (12×12).
        let cp =
            CreasePattern::from_json_str(include_str!("../tests/fixtures/miura_3x3.json")).unwrap();
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        let fold: Vec<usize> =
            (0..cp.creases.len()).filter(|&c| cp.creases[c].assignment.is_fold()).collect();
        let semilla: Vec<f64> = (0..cp.creases.len())
            .map(|c| SEED_FOLD * branch_sign(cp.creases[c].target_fold_angle))
            .collect();
        let j = constraint_jacobian(&cp, &interior, &semilla, &fold);
        let g = constraints(&cp, &interior, &semilla);
        if let Some(qr) = qr_step_if_full_rank(&j, &g) {
            assert!(dif_rel(&qr, &paso_svd(&j, &g)) < 1e-10);
        }
    }

    /// GARANTIZA: si J PIERDE RANGO, no hay atajo: devuelve `None` y el paso
    /// sigue siendo la pseudo-inversa de mínima norma (con J deficiente, la QR
    /// daría OTRA solución de mínimos cuadrados, no la de mínima norma).
    #[test]
    fn a_rank_deficient_jacobian_falls_back_to_the_svd() {
        let mut j = DMatrix::from_fn(30, 12, |r, c| ((r * 7 + c * 13) % 23) as f64 - 11.0);
        let copia = j.column(3).clone_owned();
        j.set_column(7, &copia); // dos columnas iguales: rango 11
        let g = DVector::from_fn(30, |r, _| r as f64);
        assert!(qr_step_if_full_rank(&j, &g).is_none());
        assert_eq!(least_squares_step(&j, &g), paso_svd(&j, &g), "vuelve a la SVD, exacto");

        // El estado PLANO es la bifurcación: ahí J degenera en un patrón real.
        let cp =
            CreasePattern::from_json_str(include_str!("../tests/fixtures/miura_3x3.json")).unwrap();
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        let fold: Vec<usize> =
            (0..cp.creases.len()).filter(|&c| cp.creases[c].assignment.is_fold()).collect();
        let plano = vec![0.0; cp.creases.len()];
        let j = constraint_jacobian(&cp, &interior, &plano, &fold);
        let g = constraints(&cp, &interior, &plano);
        assert!(qr_step_if_full_rank(&j, &g).is_none(), "en el plano J es deficiente");
    }

    /// GARANTIZA: con MENOS ecuaciones que incógnitas la QR de J no da la
    /// solución de mínima norma, así que tampoco hay atajo.
    #[test]
    fn an_underdetermined_jacobian_falls_back_to_the_svd() {
        let j = DMatrix::from_fn(6, 9, |r, c| {
            ((r * 5 + c * 3) % 11) as f64 + if r == c { 4.0 } else { 0.0 }
        });
        let g = DVector::from_fn(6, |r, _| 1.0 + r as f64);
        assert!(qr_step_if_full_rank(&j, &g).is_none());
        assert_eq!(least_squares_step(&j, &g), paso_svd(&j, &g));
    }

    /// Ángulos deterministas en (−π, π): un LCG, para no depender de `rand`.
    fn angulos(n: usize, semilla: u64) -> Vec<f64> {
        let mut x = semilla;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                ((x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) * std::f64::consts::PI
            })
            .collect()
    }

    /// GARANTIZA: `constraint_jacobian` da el MISMO Jacobiano, BIT A BIT, que
    /// la fuerza bruta de siempre, en todos los fixtures, en varios estados
    /// (plano, la semilla del solver, ángulos arbitrarios) y con subconjuntos
    /// de variables (como el `free` de la continuación).
    ///
    /// Es la red de una refactorización de RENDIMIENTO: el solver tiene que ver
    /// exactamente los mismos números, porque sus veredictos (el GDL, el colapso
    /// al plano) dependen de umbrales, y un bit distinto podría cruzarlos.
    #[test]
    fn the_jacobian_is_bit_for_bit_the_brute_force_one() {
        let fixtures = [
            include_str!("../tests/fixtures/miura_3x3.json"),
            include_str!("../tests/fixtures/non_rigid.json"),
            include_str!("../tests/fixtures/single_vertex_miura.json"),
            include_str!("../tests/fixtures/kawasaki_violation.json"),
            include_str!("../tests/fixtures/maekawa_violation.json"),
        ];
        let mut comparados = 0;
        for json in fixtures {
            let cp = CreasePattern::from_json_str(json).unwrap();
            let interior: Vec<VertexId> = cp.interior_vertices().collect();
            let fold: Vec<usize> =
                (0..cp.creases.len()).filter(|&c| cp.creases[c].assignment.is_fold()).collect();
            let todas: Vec<usize> = (0..cp.creases.len()).collect();
            let alternas: Vec<usize> = fold.iter().copied().step_by(2).collect();
            let semilla: Vec<f64> = (0..cp.creases.len())
                .map(|c| SEED_FOLD * branch_sign(cp.creases[c].target_fold_angle))
                .collect();
            let estados = [
                vec![0.0; cp.creases.len()],
                semilla,
                angulos(cp.creases.len(), 7),
                angulos(cp.creases.len(), 99),
            ];
            for fa in &estados {
                for vars in [&fold, &todas, &alternas] {
                    let nuevo = constraint_jacobian(&cp, &interior, fa, vars);
                    let viejo = jacobiano_de_referencia(&cp, &interior, fa, vars);
                    assert_eq!(nuevo.shape(), viejo.shape());
                    for (a, b) in nuevo.iter().zip(viejo.iter()) {
                        assert_eq!(a.to_bits(), b.to_bits(), "difiere: {a:e} frente a {b:e}");
                    }
                    comparados += 1;
                }
            }
        }
        assert_eq!(comparados, 5 * 4 * 3);
    }
}
