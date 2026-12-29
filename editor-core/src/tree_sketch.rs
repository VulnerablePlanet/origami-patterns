//! Boceto de ÁRBOL («stick figure»): el muñeco de palos que describe la FORMA
//! del modelo, antes de que exista un solo pliegue (Fase 8.10, hito B).
//!
//! # Por qué esto y no más herramientas de dibujar líneas
//!
//! Hasta aquí el editor trabajaba al nivel del PLIEGUE: el usuario traza montes
//! y valles y el motor comprueba si eso pliega. Ese nivel tiene un techo duro, y
//! el usuario se dio de bruces con él: dibujó ocho radios en una hoja y recibió
//! «4M/4V, Maekawa exige diferencia 2». No es un fallo de la herramienta, es que
//! ese patrón NO PLIEGA PLANO — ninguna herramienta lo arreglará, porque el
//! teorema no se negocia. Y para un modelo complejo (un gecko, un escarabajo)
//! acertar a mano con cientos de pliegues que cumplan Kawasaki y Maekawa a la
//! vez es sencillamente imposible.
//!
//! El método de Lang le da la vuelta al problema: en vez de dibujar pliegues y
//! comprobar si pliegan, se describe la FORMA deseada como un árbol de puntas y
//! se DERIVA un patrón que pliega por construcción. Este módulo es el estado de
//! esa descripción.
//!
//! # El dibujo ES el modelo
//!
//! La longitud de cada arista se DERIVA de la geometría dibujada; no se guarda
//! aparte. Una sola fuente de verdad: mover un nodo cambia la punta, y no hay
//! forma de que el número y el dibujo se contradigan. Es lo que hace TreeMaker y
//! es lo que evita la clase entera de errores «el dibujo dice una cosa y el
//! modelo otra».
//!
//! # Frontera
//!
//! Módulo PURO: sin Bevy, sin egui, sin E/S. Las posiciones están en las mismas
//! coordenadas de lienzo que el resto del editor. La conversión a patrón vive en
//! `engine::design`; aquí solo se construye y valida el árbol.

use engine::tree::{NodeId, Tree, TreeEdge, TreeError};
use nalgebra::Point2;

/// Arista del boceto: un hueso del muñeco. La LONGITUD no está aquí a
/// propósito — se calcula de las posiciones (ver módulo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SketchEdge {
    pub a: usize,
    pub b: usize,
}

/// Motivos por los que una operación sobre el boceto NO se aplica.
///
/// Cada variante nombra la CAUSA en el vocabulario del usuario («ya están
/// unidos», «cerraría un ciclo»), porque estos mensajes se le enseñan tal cual
/// mientras dibuja.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SketchError {
    UnknownNode(usize),
    SelfLoop(usize),
    /// Ya hay un hueso entre esos dos nodos.
    DuplicateEdge {
        a: usize,
        b: usize,
    },
    /// Unirlos cerraría un ciclo, y un árbol no tiene ciclos.
    WouldCreateCycle {
        a: usize,
        b: usize,
    },
    /// El nodo es INTERIOR (grado ≥ 2): borrarlo partiría el muñeco. Lleva el
    /// grado para poder decir cuántos huesos hay que quitar antes.
    WouldDisconnect(usize, usize),
    ZeroLength {
        a: usize,
        b: usize,
    },
}

impl std::fmt::Display for SketchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SketchError::UnknownNode(n) => write!(f, "el nodo {n} no existe en el boceto"),
            SketchError::SelfLoop(n) => {
                write!(f, "un hueso no puede unir el nodo {n} consigo mismo")
            }
            SketchError::DuplicateEdge { a, b } => write!(f, "los nodos {a} y {b} ya están unidos"),
            SketchError::WouldCreateCycle { a, b } => write!(
                f,
                "unir {a} con {b} cerraría un CICLO, y un árbol no tiene ciclos: cada punta debe colgar de un solo camino"
            ),
            SketchError::WouldDisconnect(n, degree) => write!(
                f,
                "el nodo {n} es interior (une {degree} huesos); borrarlo partiría el muñeco en trozos sueltos. Borra antes las puntas que cuelgan de él"
            ),
            SketchError::ZeroLength { a, b } => {
                write!(f, "el hueso {a}–{b} tiene longitud cero: separa los nodos")
            }
        }
    }
}

impl std::error::Error for SketchError {}

/// Veredicto VIVO del boceto, para pintarlo mientras se dibuja.
///
/// No es un `Result`: un boceto a medias no es un error, es un boceto a medias.
/// Confundir «todavía no» con «mal» llena la pantalla de rojo mientras el
/// usuario trabaja y le enseña a ignorar los avisos.
#[derive(Debug, Clone, PartialEq)]
pub enum SketchStatus {
    /// Menos de dos nodos: aún no hay muñeco.
    Empty,
    /// Hay nodos sueltos sin unir al resto. Es el estado NORMAL a mitad de
    /// dibujo, no un fallo.
    Incomplete { unconnected: usize },
    /// Es un árbol del motor válido: se puede mandar a diseñar. Que el DISEÑO
    /// salga adelante es otra pregunta (empaquetado, convexidad de los
    /// polígonos activos) y la responde `engine::design` con su propio error.
    Ready { leaves: usize },
    /// El grafo está conectado pero el motor lo rechaza como árbol. `reason` ya
    /// viene redactado para el usuario.
    Invalid { reason: String },
}

impl SketchStatus {
    /// ¿Se puede pedir el patrón ahora mismo? Gobierna el habilitado del botón:
    /// UNA definición, no una copia en la UI.
    pub fn is_ready(&self) -> bool {
        matches!(self, SketchStatus::Ready { .. })
    }
}

/// El muñeco de palos en edición.
///
/// Invariante mantenido por las operaciones: el grafo NUNCA tiene ciclos ni
/// aristas repetidas. Puede estar DESCONECTADO (nodos sueltos a mitad de
/// dibujo); eso lo reporta [`SketchStatus`], no se prohíbe.
///
/// Se guarda con el proyecto (`EditorDocument::tree`). El archivo puede venir editado a
/// mano, así que se lee por [`TreeSketchFile`], que rehace el boceto con las operaciones
/// de siempre: un archivo con ciclos o índices fuera de rango no llega a existir aquí.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "TreeSketchFile", into = "TreeSketchFile")]
pub struct TreeSketch {
    pub(crate) nodes: Vec<Point2<f64>>,
    pub(crate) edges: Vec<SketchEdge>,
    /// Cómo se llama cada nodo («head»), o vacío. Siempre uno por nodo.
    pub(crate) names: Vec<String>,
    /// Ver [`TreeSketch::set_body_width`].
    body_width: Option<f64>,
    /// Siempre en huesos que existen. Ver [`Ridge`].
    ridges: Vec<Ridge>,
}

/// Una CRESTA del tronco: papel reservado para un pliegue que cruza la espalda de lado a lado, como una
/// fila de escamas. Va en un hueso y no es una punta: no cuenta para la forma ni para la simetría.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Ridge {
    /// Los nodos del hueso.
    pub bone: [usize; 2],
    /// Dónde: la parte del hueso recorrida desde `bone[0]`, entre 0 y 1. Así aguanta que el hueso cambie de
    /// longitud.
    pub at: f64,
    /// Cuánto sobresale, en las unidades de las longitudes.
    pub height: f64,
}

/// El boceto tal como va en el archivo: posiciones y pares de nodos.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct TreeSketchFile {
    nodes: Vec<[f64; 2]>,
    bones: Vec<[usize; 2]>,
    /// Solo si alguno tiene nombre: un árbol dibujado a mano da el mismo archivo que antes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    names: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    body_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ridges: Vec<Ridge>,
}

impl From<TreeSketch> for TreeSketchFile {
    fn from(s: TreeSketch) -> Self {
        TreeSketchFile {
            body_width: s.body_width,
            ridges: s.ridges,
            nodes: s.nodes.iter().map(|p| [p.x, p.y]).collect(),
            bones: s.edges.iter().map(|e| [e.a, e.b]).collect(),
            names: if s.names.iter().all(String::is_empty) { Vec::new() } else { s.names },
        }
    }
}

impl TryFrom<TreeSketchFile> for TreeSketch {
    type Error = String;

    fn try_from(file: TreeSketchFile) -> Result<Self, String> {
        let mut sketch = TreeSketch::new();
        for [x, y] in file.nodes {
            if !x.is_finite() || !y.is_finite() {
                return Err("el árbol tiene una posición no finita".to_string());
            }
            sketch.add_node(Point2::new(x, y));
        }
        for (node, name) in sketch.names.iter_mut().zip(file.names) {
            *node = name;
        }
        for [a, b] in file.bones {
            sketch.connect(a, b).map_err(|e| format!("árbol inválido: {e}"))?;
        }
        if !sketch.set_body_width(file.body_width) {
            return Err("ancho del cuerpo fuera de rango".to_string());
        }
        sketch.set_ridges(file.ridges).map_err(|e| format!("árbol inválido: {e}"))?;
        Ok(sketch)
    }
}

impl TreeSketch {
    pub fn new() -> Self {
        Self::default()
    }

    /// Los anchos del cuerpo que se admiten.
    pub const BODY_WIDTHS: std::ops::RangeInclusive<f64> = 0.1..=1000.0;

    /// El ancho del tronco, de la cabeza a la cola, en las mismas unidades que las longitudes: una
    /// espalda lisa con las patas a los lados. `None` = estrecho, como sale siempre. `false` si no está
    /// en [`Self::BODY_WIDTHS`].
    pub fn set_body_width(&mut self, width: Option<f64>) -> bool {
        let fits = width.is_none_or(|w| Self::BODY_WIDTHS.contains(&w));
        if fits {
            self.body_width = width;
        }
        fits
    }

    pub fn body_width(&self) -> Option<f64> {
        self.body_width
    }

    /// Crestas por figura. Cada una acorta la espalda y no los lados, que asoman más: con más de estas ya no
    /// compensa (`docs/estudio-escamas-lomo.md`).
    pub const MAX_RIDGES: usize = 4;
    /// Lo que puede sobresalir una cresta.
    pub const RIDGE_HEIGHTS: std::ops::RangeInclusive<f64> = 0.1..=1000.0;

    pub fn ridges(&self) -> &[Ridge] {
        &self.ridges
    }

    /// Cambia todas las crestas. Si alguna no vale, no cambia nada.
    pub fn set_ridges(&mut self, ridges: Vec<Ridge>) -> Result<(), String> {
        if ridges.len() > Self::MAX_RIDGES {
            return Err(format!("una figura admite hasta {} crestas", Self::MAX_RIDGES));
        }
        for r in &ridges {
            if self.edge_between(r.bone[0], r.bone[1]).is_none() {
                return Err("una cresta está en un hueso que no existe".to_string());
            }
            if !(r.at > 0.0 && r.at < 1.0) {
                return Err("una cresta va dentro de su hueso, sin tocar los extremos".to_string());
            }
            if !Self::RIDGE_HEIGHTS.contains(&r.height) {
                let (low, high) = (Self::RIDGE_HEIGHTS.start(), Self::RIDGE_HEIGHTS.end());
                return Err(format!("lo que sobresale una cresta va de {low} a {high}"));
            }
        }
        self.ridges = ridges;
        Ok(())
    }

    /// Dónde está una cresta en el dibujo.
    pub fn ridge_point(&self, r: &Ridge) -> Point2<f64> {
        let [a, b] = r.bone.map(|i| self.nodes[i]);
        a + (b - a) * r.at
    }

    /// Los nodos han cambiado de número (`None` = ya no está): las crestas siguen en su hueso, y las de uno
    /// que ya no existe se van con él.
    pub(crate) fn renumber_ridges(&mut self, new: impl Fn(usize) -> Option<usize>) {
        let mut ridges = std::mem::take(&mut self.ridges);
        ridges.retain_mut(|r| match r.bone.map(&new) {
            [Some(a), Some(b)] => {
                r.bone = [a, b];
                self.edge_between(a, b).is_some()
            }
            _ => false,
        });
        self.ridges = ridges;
    }

    /// Se ha metido el nodo `new` en el hueso `[a, b]`, a la fracción `t` desde `a`.
    pub(crate) fn split_ridges(&mut self, [a, b]: [usize; 2], new: usize, t: f64) {
        self.ridges.retain_mut(|r| {
            if r.bone == [b, a] {
                *r = Ridge { bone: [a, b], at: 1.0 - r.at, ..*r };
            }
            if r.bone != [a, b] {
                return true;
            }
            *r = if r.at < t {
                Ridge { bone: [a, new], at: r.at / t, ..*r }
            } else {
                Ridge { bone: [new, b], at: (r.at - t) / (1.0 - t), ..*r }
            };
            // Justo en la articulación nueva no cabe.
            r.at > 0.0 && r.at < 1.0
        });
    }

    pub fn nodes(&self) -> &[Point2<f64>] {
        &self.nodes
    }

    pub fn edges(&self) -> &[SketchEdge] {
        &self.edges
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Longitud del hueso `i`, DERIVADA de las posiciones.
    pub fn edge_length(&self, i: usize) -> Option<f64> {
        let e = self.edges.get(i)?;
        Some((self.nodes[e.b] - self.nodes[e.a]).norm())
    }

    /// Añade un nodo suelto y devuelve su índice.
    pub fn add_node(&mut self, p: Point2<f64>) -> usize {
        self.nodes.push(p);
        self.names.push(String::new());
        self.nodes.len() - 1
    }

    /// El gesto NATURAL de dibujar un muñeco: sacar una punta nueva desde un
    /// nodo que ya existe. Un solo paso en vez de «crear nodo» + «unir», que es
    /// como se dibuja de verdad.
    pub fn grow_from(&mut self, from: usize, p: Point2<f64>) -> Result<usize, SketchError> {
        if from >= self.nodes.len() {
            return Err(SketchError::UnknownNode(from));
        }
        let new = self.add_node(p);
        // `connect` no puede fallar aquí (nodo recién creado, sin aristas), pero
        // se pasa por él igualmente: si algún día cambia la política de unión,
        // este camino la hereda en vez de esquivarla.
        match self.connect(from, new) {
            Ok(()) => Ok(new),
            Err(err) => {
                self.nodes.pop();
                self.names.pop();
                Err(err)
            }
        }
    }

    /// Une dos nodos existentes. Rechaza bucles, repeticiones y CICLOS.
    pub fn connect(&mut self, a: usize, b: usize) -> Result<(), SketchError> {
        if a >= self.nodes.len() {
            return Err(SketchError::UnknownNode(a));
        }
        if b >= self.nodes.len() {
            return Err(SketchError::UnknownNode(b));
        }
        if a == b {
            return Err(SketchError::SelfLoop(a));
        }
        if self.edge_between(a, b).is_some() {
            return Err(SketchError::DuplicateEdge { a, b });
        }
        // En un grafo SIN ciclos, unir dos nodos crea uno exactamente cuando ya
        // estaban en la misma componente. No hace falta buscar el ciclo.
        if self.same_component(a, b) {
            return Err(SketchError::WouldCreateCycle { a, b });
        }
        self.edges.push(SketchEdge { a, b });
        Ok(())
    }

    /// Mueve un nodo. Cambia la longitud de todos sus huesos, que es justo el
    /// sentido de «el dibujo es el modelo».
    pub fn move_node(&mut self, i: usize, p: Point2<f64>) -> Result<(), SketchError> {
        let slot = self.nodes.get_mut(i).ok_or(SketchError::UnknownNode(i))?;
        *slot = p;
        Ok(())
    }

    /// Borra un nodo y sus huesos. Rechaza los INTERIORES (grado ≥ 2): borrarlos
    /// partiría el muñeco, y devolver un montón de trozos sueltos por un click
    /// es una sorpresa desagradable.
    pub fn remove_node(&mut self, i: usize) -> Result<(), SketchError> {
        if i >= self.nodes.len() {
            return Err(SketchError::UnknownNode(i));
        }
        let degree = self.degree(i);
        if degree >= 2 {
            return Err(SketchError::WouldDisconnect(i, degree));
        }
        self.edges.retain(|e| e.a != i && e.b != i);
        self.nodes.remove(i);
        self.names.remove(i);
        // Reindexado: todo lo que estaba por encima del hueco baja uno.
        for e in &mut self.edges {
            if e.a > i {
                e.a -= 1;
            }
            if e.b > i {
                e.b -= 1;
            }
        }
        self.renumber_ridges(|n| (n != i).then_some(if n > i { n - 1 } else { n }));
        Ok(())
    }

    /// Borra un hueso por su índice. Siempre es seguro: partir el árbol en dos
    /// componentes es un estado LEGÍTIMO a mitad de dibujo.
    pub fn remove_edge(&mut self, i: usize) -> bool {
        if i < self.edges.len() {
            self.edges.remove(i);
            self.renumber_ridges(Some);
            true
        } else {
            false
        }
    }

    /// Nodo más cercano a `p` dentro de `radius`, para el picking del ratón.
    pub fn nearest_node(&self, p: Point2<f64>, radius: f64) -> Option<usize> {
        self.nodes
            .iter()
            .enumerate()
            .map(|(i, q)| (i, (q - p).norm()))
            .filter(|(_, d)| *d <= radius)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// Grado de un nodo: cuántos huesos salen de él. Grado 1 = PUNTA.
    pub fn degree(&self, i: usize) -> usize {
        self.edges.iter().filter(|e| e.a == i || e.b == i).count()
    }

    pub(crate) fn edge_between(&self, a: usize, b: usize) -> Option<usize> {
        self.edges.iter().position(|e| (e.a == a && e.b == b) || (e.a == b && e.b == a))
    }

    fn same_component(&self, a: usize, b: usize) -> bool {
        let mut seen = vec![false; self.nodes.len()];
        let mut stack = vec![a];
        seen[a] = true;
        while let Some(n) = stack.pop() {
            if n == b {
                return true;
            }
            for e in &self.edges {
                let next = if e.a == n {
                    e.b
                } else if e.b == n {
                    e.a
                } else {
                    continue;
                };
                if !seen[next] {
                    seen[next] = true;
                    stack.push(next);
                }
            }
        }
        false
    }

    /// Nodos que no cuelgan de la componente del nodo 0.
    fn unconnected_count(&self) -> usize {
        if self.nodes.is_empty() {
            return 0;
        }
        (1..self.nodes.len()).filter(|&i| !self.same_component(0, i)).count()
    }

    /// Construye el árbol del MOTOR con las longitudes derivadas del dibujo.
    ///
    /// Aquí es donde el boceto deja de ser dibujo y pasa a ser un modelo con
    /// invariantes: `Tree::new` valida conectividad, aciclicidad y longitudes
    /// positivas. No se duplica esa validación — se DELEGA.
    pub fn to_tree(&self) -> Result<Tree, SketchToTreeError> {
        for (i, e) in self.edges.iter().enumerate() {
            let len = self.edge_length(i).expect("índice válido por iteración");
            if len <= 0.0 {
                return Err(SketchToTreeError::Sketch(SketchError::ZeroLength { a: e.a, b: e.b }));
            }
        }
        let edges: Vec<TreeEdge> = self
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| {
                TreeEdge::new(
                    e.a as NodeId,
                    e.b as NodeId,
                    self.edge_length(i).expect("índice válido por iteración"),
                )
            })
            .collect();
        Tree::new(self.nodes.len(), &edges).map_err(SketchToTreeError::Tree)
    }

    /// Veredicto vivo para pintar mientras se dibuja.
    ///
    /// NO comprueba la condición de árbol, y no es un olvido: esa condición se
    /// evalúa sobre las posiciones de las HOJAS EN EL PAPEL, y el boceto no las
    /// tiene — las BUSCA el empaquetado en `design_from_tree`. Preguntarla aquí
    /// obligaría a inventar unas posiciones cualesquiera y el semáforo diría
    /// algo que no significa nada. Lo que este veredicto promete es exactamente
    /// lo que puede prometer: «esto es un árbol y se puede mandar a diseñar».
    pub fn status(&self) -> SketchStatus {
        if self.nodes.len() < 2 {
            return SketchStatus::Empty;
        }
        let unconnected = self.unconnected_count();
        if unconnected > 0 {
            return SketchStatus::Incomplete { unconnected };
        }
        match self.to_tree() {
            Ok(tree) => SketchStatus::Ready { leaves: tree.leaves().len() },
            Err(err) => SketchStatus::Invalid { reason: err.to_string() },
        }
    }
}

/// Fallo al convertir el boceto en árbol del motor: o es del dibujo, o es del
/// motor. No se aplanan en un `String` — quien llame puede distinguirlos.
#[derive(Debug, Clone, PartialEq)]
pub enum SketchToTreeError {
    Sketch(SketchError),
    Tree(TreeError),
}

impl std::fmt::Display for SketchToTreeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SketchToTreeError::Sketch(e) => write!(f, "{e}"),
            SketchToTreeError::Tree(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SketchToTreeError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point2<f64> {
        Point2::new(x, y)
    }

    /// Un muñeco en Y: centro con tres puntas. El caso más pequeño con un nodo
    /// interior de verdad.
    fn y_shape() -> TreeSketch {
        let mut s = TreeSketch::new();
        let c = s.add_node(p(0.0, 0.0));
        s.grow_from(c, p(1.0, 0.0)).unwrap();
        s.grow_from(c, p(-0.5, 0.9)).unwrap();
        s.grow_from(c, p(-0.5, -0.9)).unwrap();
        s
    }

    #[test]
    fn growing_from_a_node_creates_the_node_and_the_bone_in_one_step() {
        let mut s = TreeSketch::new();
        let a = s.add_node(p(0.0, 0.0));
        let b = s.grow_from(a, p(3.0, 4.0)).unwrap();

        assert_eq!(s.nodes().len(), 2);
        assert_eq!(s.edges().len(), 1);
        assert_eq!(b, 1);
        // La longitud NO se guarda: se deriva. 3-4-5.
        assert!((s.edge_length(0).unwrap() - 5.0).abs() < 1e-12);
    }

    #[test]
    fn moving_a_node_changes_the_length_because_the_drawing_is_the_model() {
        let mut s = TreeSketch::new();
        let a = s.add_node(p(0.0, 0.0));
        let b = s.grow_from(a, p(1.0, 0.0)).unwrap();
        assert!((s.edge_length(0).unwrap() - 1.0).abs() < 1e-12);

        s.move_node(b, p(2.0, 0.0)).unwrap();

        assert!((s.edge_length(0).unwrap() - 2.0).abs() < 1e-12);
    }

    #[test]
    fn closing_a_cycle_is_rejected_by_name() {
        let mut s = TreeSketch::new();
        let a = s.add_node(p(0.0, 0.0));
        let b = s.grow_from(a, p(1.0, 0.0)).unwrap();
        let c = s.grow_from(b, p(1.0, 1.0)).unwrap();

        // a–b–c ya es un camino; unir c con a lo cerraría.
        assert_eq!(s.connect(c, a), Err(SketchError::WouldCreateCycle { a: c, b: a }));
        assert_eq!(s.edges().len(), 2, "el rechazo no deja rastro");
    }

    #[test]
    fn joining_the_same_pair_twice_is_rejected() {
        let mut s = TreeSketch::new();
        let a = s.add_node(p(0.0, 0.0));
        let b = s.grow_from(a, p(1.0, 0.0)).unwrap();

        assert_eq!(s.connect(b, a), Err(SketchError::DuplicateEdge { a: b, b: a }));
    }

    #[test]
    fn an_interior_node_cannot_be_deleted_because_it_would_shatter_the_figure() {
        let mut s = y_shape();
        // El nodo 0 une tres huesos.
        assert_eq!(s.remove_node(0), Err(SketchError::WouldDisconnect(0, 3)));
        assert_eq!(s.nodes().len(), 4);
    }

    #[test]
    fn deleting_a_tip_reindexes_the_remaining_bones() {
        let mut s = y_shape();
        // Borra la punta 1; las puntas 2 y 3 pasan a ser 1 y 2.
        s.remove_node(1).unwrap();

        assert_eq!(s.nodes().len(), 3);
        assert_eq!(s.edges().len(), 2);
        for e in s.edges() {
            assert!(e.a < 3 && e.b < 3, "arista {e:?} apunta fuera del boceto");
        }
        // El centro sigue siendo el centro.
        assert_eq!(s.degree(0), 2);
    }

    #[test]
    fn the_engine_tree_carries_the_drawn_lengths() {
        let s = y_shape();
        let tree = s.to_tree().unwrap();

        assert_eq!(tree.node_count(), 4);
        assert_eq!(tree.leaves().len(), 3);
        // El brazo horizontal mide 1 y los otros dos, √(0.25+0.81).
        let expected = (0.25f64 + 0.81).sqrt();
        let lengths: Vec<f64> = tree.edges().iter().map(|e| e.length).collect();
        assert!((lengths[0] - 1.0).abs() < 1e-12);
        assert!((lengths[1] - expected).abs() < 1e-12);
        assert!((lengths[2] - expected).abs() < 1e-12);
    }

    #[test]
    fn a_half_drawn_figure_reports_incomplete_not_invalid() {
        let mut s = y_shape();
        // Un nodo suelto que todavía no se ha unido: pasa constantemente
        // mientras se dibuja, y NO es un error.
        s.add_node(p(5.0, 5.0));

        assert_eq!(s.status(), SketchStatus::Incomplete { unconnected: 1 });
    }

    #[test]
    fn a_single_node_is_empty_not_broken() {
        let mut s = TreeSketch::new();
        s.add_node(p(0.0, 0.0));

        assert_eq!(s.status(), SketchStatus::Empty);
        assert!(!s.status().is_ready());
    }

    /// El semáforo verde y el motor deben decir lo MISMO. Si `status` dice
    /// Ready, `to_tree` no puede fallar; si dice cualquier otra cosa, no puede
    /// tener éxito. Ese es el contrato entero del semáforo, y sin este test la
    /// UI podría habilitar un botón que revienta al pulsarlo.
    #[test]
    fn the_green_light_never_disagrees_with_the_engine() {
        let mut lone = TreeSketch::new();
        lone.add_node(p(0.0, 0.0));

        let mut island = y_shape();
        island.add_node(p(5.0, 5.0));

        let mut degenerate = TreeSketch::new();
        let a = degenerate.add_node(p(1.0, 1.0));
        degenerate.grow_from(a, p(1.0, 1.0)).unwrap(); // hueso de longitud 0

        for (name, s) in
            [("suelto", lone), ("isla", island), ("degenerado", degenerate), ("Y", y_shape())]
        {
            assert_eq!(
                s.status().is_ready(),
                s.to_tree().is_ok(),
                "el semáforo miente en «{name}»: {:?}",
                s.status()
            );
        }
    }

    #[test]
    fn growing_from_a_node_that_does_not_exist_leaves_no_orphan_node() {
        let mut s = TreeSketch::new();
        assert_eq!(s.grow_from(7, p(1.0, 1.0)), Err(SketchError::UnknownNode(7)));
        assert!(s.is_empty(), "un fallo no debe dejar nodos sueltos detrás");
    }

    #[test]
    fn picking_returns_the_closest_node_within_the_radius() {
        let s = y_shape();

        assert_eq!(s.nearest_node(p(0.9, 0.05), 0.2), Some(1));
        assert_eq!(s.nearest_node(p(9.0, 9.0), 0.2), None);
    }
}
