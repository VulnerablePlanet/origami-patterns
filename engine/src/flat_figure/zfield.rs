//! z por punto del overlay: nodos, componentes fuertemente conexas, camino más largo y
//! puntos de Steiner (2A.3-2A.5).

use crate::flat_figure::triangulate::{triangulate_cell, TriangulationError};
use crate::flat_layers::math::{min_line_length, Pt};
use crate::flat_layers::state::LayerState;
use crate::flat_layers::{FlatInput, OverlayGraph};
use nalgebra::Point3;
use std::collections::{BTreeMap, BTreeSet};

/// De qué punto del papel es un nodo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaperRef {
    /// La imagen de un vértice del patrón.
    Vertex(usize),
    /// Un punto de una arista compartida por dos caras (o de borde) que no es un vértice.
    Crease { crease: usize },
    /// Un punto interior de una cara.
    Interior { face: usize },
}

/// Un nodo de la figura: un punto del overlay con su altura entera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FigureNode {
    /// Índice en [`FlatFigure::points`].
    pub point: u32,
    /// Altura en unidades de grosor: `z = k · grosor`.
    pub k: u32,
    pub paper: PaperRef,
}

/// Un triángulo de la malla: de la cara `face`, con tres nodos antihorarios en el plano.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FigureTriangle {
    pub face: u32,
    pub nodes: [u32; 3],
}

/// Avisos que no impiden la figura pero hay que mirar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZNote {
    /// Una componente fuertemente conexa arrastra un punto INTERIOR de una cara: una cara
    /// toca una capa ajena en mitad de su superficie (solo en estados cíclicos).
    InteriorContact { point: usize, faces: Vec<usize> },
}

/// Por qué no hay figura. Nunca se inventa una.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZFieldError {
    /// Entradas incoherentes entre sí (pilas, celdas, caras, índices).
    BadInput(&'static str),
    /// La pila de una celda no tiene las caras de la celda (estado de otro patrón).
    StackMismatch { cell: usize },
    /// Una cara de la pila no tiene nodo en una esquina de su celda.
    MissingNode { cell: usize, face: usize },
    /// El grosor no es un número finito positivo.
    BadThickness,
    /// Un vértice del patrón no tiene punto en el overlay.
    MissingVertexPoint { vertex: usize },
    /// Una celda no se triangula.
    Triangulation { cell: usize, error: TriangulationError },
    /// Un pellizco que arrastra un punto INTERIOR de una cara ([`ZNote::InteriorContact`]) y la
    /// figura resultante viola las capas o se atraviesa: no hay figura (nunca se inventa una).
    Pinch { point: usize, faces: Vec<usize> },
    /// La figura construida no cumple el orden de capas o se atraviesa y ningún pellizco lo
    /// explica: no hay figura. El texto dice qué comprobación falló.
    ZInfeasible(&'static str),
}

/// Cifras de la construcción.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FigureStats {
    pub points: usize,
    pub cells: usize,
    pub nodes: usize,
    pub triangles: usize,
    /// Puntos de Steiner añadidos.
    pub steiner: usize,
    /// Puntos del overlay donde alguna componente fuertemente conexa junta varios nodos.
    pub pinch_points: usize,
    /// Nodos que desaparecen por colapsar componentes (nodos − componentes).
    pub merged_nodes: usize,
    /// Máximo de caras distintas que tocan un punto del overlay.
    pub max_faces_at_point: u32,
    /// Altura de pila máxima de una celda.
    pub max_stack: u32,
    /// Mayor `k` de todos los nodos (con Steiner).
    pub max_k: u32,
    /// Mayor `k` de un nodo que es imagen de un vértice del patrón.
    pub max_vertex_k: u32,
    /// Vértices del patrón que no eran un punto del overlay (un vértice recto en mitad de un
    /// pliegue) y se insertaron en su segmento y en las celdas que lo bordean.
    pub vertex_points_added: usize,
    /// Celdas sin triángulos (astillas dentro del `eps` del overlay).
    pub empty_cells: usize,
    /// Mayor distancia entre la posición plana de un vértice y su punto del overlay.
    pub max_vertex_offset: f64,
    /// `eps` del overlay (`d / 2^eps_i`).
    pub overlay_eps: f64,
}

/// La figura final: malla de triángulos con alturas enteras.
#[derive(Debug, Clone, PartialEq)]
pub struct FlatFigure {
    /// Puntos del overlay seguidos de los puntos de Steiner (coordenadas del plano plegado).
    pub points: Vec<Pt>,
    pub nodes: Vec<FigureNode>,
    pub triangles: Vec<FigureTriangle>,
    /// Grosor: la unidad de altura.
    pub thickness: f64,
    pub notes: Vec<ZNote>,
    pub stats: FigureStats,
    vertex_node: Vec<Option<u32>>,
}

impl FlatFigure {
    /// Posición 3D de cada nodo: `(x, y)` del punto y `z = k · grosor`.
    pub fn positions_3d(&self) -> Vec<Point3<f64>> {
        self.nodes
            .iter()
            .map(|n| {
                let p = self.points[n.point as usize];
                Point3::new(p[0], p[1], f64::from(n.k) * self.thickness)
            })
            .collect()
    }

    /// El nodo del vértice `v` del patrón (`None` si el vértice no tiene caras).
    pub fn vertex_node(&self, v: usize) -> Option<u32> {
        self.vertex_node.get(v).copied().flatten()
    }

    /// Altura del vértice `v` del patrón.
    pub fn vertex_z(&self, v: usize) -> Option<f64> {
        let n = self.nodes.get(self.vertex_node(v)? as usize)?;
        Some(f64::from(n.k) * self.thickness)
    }
}

/// Opciones de [`build_flat_figure_with`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FigureOptions {
    /// Altura de un escalón (el grosor del contacto).
    pub thickness: f64,
    /// Añadir puntos de Steiner donde un par consecutivo de la pila queda sin separación en
    /// las tres esquinas de un triángulo. Apagarlo solo sirve para medir cuántas veces hace
    /// falta: sin él la malla puede tener capas coplanares y solapadas.
    pub steiner: bool,
}

/// Construye la figura con puntos de Steiner. `thickness` es la altura de un escalón.
pub fn build_flat_figure(
    input: &FlatInput,
    graph: &OverlayGraph,
    state: &LayerState,
    thickness: f64,
) -> Result<FlatFigure, ZFieldError> {
    build_flat_figure_with(input, graph, state, FigureOptions { thickness, steiner: true })
}

/// [`build_flat_figure`] con opciones.
pub fn build_flat_figure_with(
    input: &FlatInput,
    graph: &OverlayGraph,
    state: &LayerState,
    options: FigureOptions,
) -> Result<FlatFigure, ZFieldError> {
    build_inner(input, graph, state, options, false)
}

/// EXPERIMENTAL (spike F4-T1c «figura sin pellizcos»): la figura «EXPLOTADA». Igual que
/// [`build_flat_figure_with`], pero en cada punto del overlay las dos caras de un pliegue
/// PLEGADO (orientaciones opuestas en el estado plano) tienen nodos DISTINTOS, y un vértice da un
/// nodo por grupo de caras unidas por pliegues no plegados. Así el grafo «abajo → arriba» de un
/// punto no tiene el ciclo del pliegue que envuelve una capa, y cada cara recibe su altura de capa
/// propia en el contorno. La malla resultante NO es conexa en los pliegues plegados: es el campo
/// de alturas por cara del que parte la figura con grosor.
pub fn build_flat_figure_split(
    input: &FlatInput,
    graph: &OverlayGraph,
    state: &LayerState,
    options: FigureOptions,
) -> Result<FlatFigure, ZFieldError> {
    build_inner(input, graph, state, options, true)
}

fn build_inner(
    input: &FlatInput,
    graph: &OverlayGraph,
    state: &LayerState,
    options: FigureOptions,
    split: bool,
) -> Result<FlatFigure, ZFieldError> {
    let thickness = options.thickness;
    if !(thickness.is_finite() && thickness > 0.0) {
        return Err(ZFieldError::BadThickness);
    }
    let mut ctx = Context::new(input, graph, state)?;
    if split {
        ctx.split = Some(Split::new(input, graph));
    }
    let ctx = ctx;
    let mut stats = FigureStats {
        points: ctx.points.len(),
        cells: ctx.cells.len(),
        vertex_points_added: ctx.added_points,
        overlay_eps: ctx.eps,
        ..FigureStats::default()
    };

    // ---------------------------------------------------------------- nodos y alturas
    let mut nodes: Vec<FigureNode> = Vec::new();
    let mut notes: Vec<ZNote> = Vec::new();
    let mut vertex_node: Vec<Option<u32>> = vec![None; input.positions.len()];
    // Por punto del overlay: (cara, nodo global), ordenado por cara.
    let mut face_nodes: Vec<Vec<(usize, u32)>> = vec![Vec::new(); ctx.points.len()];
    for (p, slot) in face_nodes.iter_mut().enumerate() {
        let local = PointGraph::build(&ctx, p);
        stats.max_faces_at_point = stats.max_faces_at_point.max(local.faces.len() as u32);
        let sccs = local.solve();
        if sccs.merged > 0 {
            stats.pinch_points += 1;
            stats.merged_nodes += sccs.merged;
        }
        for faces in sccs.interior_contacts(&local) {
            notes.push(ZNote::InteriorContact { point: p, faces });
        }
        let base = nodes.len() as u32;
        for (i, key) in local.keys.iter().enumerate() {
            let paper = key.paper();
            nodes.push(FigureNode { point: p as u32, k: sccs.k[i], paper });
            if let PaperRef::Vertex(v) = paper {
                vertex_node[v] = Some(base + i as u32);
            }
        }
        *slot = local.faces.iter().map(|&(f, i)| (f, base + i as u32)).collect();
    }
    stats.max_vertex_k =
        vertex_node.iter().flatten().map(|&n| nodes[n as usize].k).max().unwrap_or(0);
    stats.max_vertex_offset = ctx.max_vertex_offset;

    // ------------------------------------------------- triangulación y puntos de Steiner
    let node_of = |p: usize, f: usize| -> Option<u32> {
        let v = &face_nodes[p];
        v.binary_search_by_key(&f, |&(g, _)| g).ok().map(|i| v[i].1)
    };
    let mut points: Vec<Pt> = ctx.points.clone();
    let mut triangles: Vec<FigureTriangle> = Vec::new();
    for (c, cycle) in ctx.cells.iter().enumerate() {
        let tris = triangulate_cell(&ctx.points, cycle, ctx.eps)
            .map_err(|error| ZFieldError::Triangulation { cell: c, error })?;
        if tris.is_empty() {
            stats.empty_cells += 1;
            continue;
        }
        let stack = &state.stacks[c];
        stats.max_stack = stats.max_stack.max(stack.len() as u32);
        for [a, b, d] in tris {
            // Los nodos de cada cara de la pila en las tres esquinas.
            let mut corner: Vec<[u32; 3]> = Vec::with_capacity(stack.len());
            for &f in stack {
                let f = f as usize;
                match (node_of(a, f), node_of(b, f), node_of(d, f)) {
                    (Some(x), Some(y), Some(z)) => corner.push([x, y, z]),
                    _ => return Err(ZFieldError::MissingNode { cell: c, face: f }),
                }
            }
            let heights: Vec<[u32; 3]> =
                corner.iter().map(|c| c.map(|n| nodes[n as usize].k)).collect();
            let needs_steiner =
                options.steiner && heights.windows(2).any(|w| (0..3).all(|i| w[0][i] == w[1][i]));
            if !needs_steiner {
                for (r, &f) in stack.iter().enumerate() {
                    triangles.push(FigureTriangle { face: f, nodes: corner[r] });
                }
                continue;
            }
            // Punto de Steiner en el centroide: la pila es estricta ahí, así que ninguna pareja
            // queda coplanar. Su altura sube de un escalón por capa sobre el promedio de las
            // esquinas (redondeado hacia arriba).
            let (pa, pb, pd) = (ctx.points[a], ctx.points[b], ctx.points[d]);
            let s = points.len() as u32;
            points.push([(pa[0] + pb[0] + pd[0]) / 3.0, (pa[1] + pb[1] + pd[1]) / 3.0]);
            stats.steiner += 1;
            let mut level: Option<u32> = None;
            for (r, &f) in stack.iter().enumerate() {
                let sum: u64 = heights[r].iter().map(|&h| u64::from(h)).sum();
                let avg_up = u32::try_from(sum.div_ceil(3)).unwrap_or(u32::MAX);
                let kk = match level {
                    Some(prev) => avg_up.max(prev.saturating_add(1)),
                    None => avg_up,
                };
                level = Some(kk);
                let ns = nodes.len() as u32;
                nodes.push(FigureNode {
                    point: s,
                    k: kk,
                    paper: PaperRef::Interior { face: f as usize },
                });
                let [x, y, z] = corner[r];
                triangles.push(FigureTriangle { face: f, nodes: [x, y, ns] });
                triangles.push(FigureTriangle { face: f, nodes: [y, z, ns] });
                triangles.push(FigureTriangle { face: f, nodes: [z, x, ns] });
            }
        }
    }
    stats.nodes = nodes.len();
    stats.triangles = triangles.len();
    stats.max_k = nodes.iter().map(|n| n.k).max().unwrap_or(0);
    Ok(FlatFigure { points, nodes, triangles, thickness, notes, stats, vertex_node })
}

// ============================================================================ contexto

/// Lo que se calcula una vez del overlay: `eps`, puntos de cada arista, punto de cada vértice,
/// celdas de cada punto.
struct Context<'a> {
    input: &'a FlatInput,
    graph: &'a OverlayGraph,
    state: &'a LayerState,
    eps: f64,
    /// Puntos del overlay más los vértices que no lo eran (insertados en su segmento).
    points: Vec<Pt>,
    /// Celdas con esos puntos insertados en sus bordes.
    cells: Vec<Vec<usize>>,
    added_points: usize,
    /// Puntos del overlay sobre cada arista de entrada (ordenados).
    edge_points: Vec<Vec<usize>>,
    /// Punto del overlay de cada vértice con aristas.
    vertex_point: Vec<Option<usize>>,
    /// Celdas que tienen cada punto como esquina.
    point_cells: Vec<Vec<usize>>,
    max_vertex_offset: f64,
    /// Modo explotado (experimental): ver [`build_flat_figure_split`].
    split: Option<Split>,
}

/// Datos del modo explotado: qué aristas son pliegues PLEGADOS y las caras de cada vértice.
struct Split {
    /// Arista con dos caras de orientación opuesta en el estado plano.
    folded: Vec<bool>,
    /// Por vértice: aristas incidentes.
    vertex_edges: Vec<Vec<usize>>,
}

impl Split {
    fn new(input: &FlatInput, graph: &OverlayGraph) -> Split {
        let flipped: Vec<bool> = input
            .faces
            .iter()
            .map(|f| {
                let mut a = 0.0;
                for k in 0..f.len() {
                    let p = input.positions[f[k]];
                    let q = input.positions[f[(k + 1) % f.len()]];
                    a += p[0] * q[1] - q[0] * p[1];
                }
                a < 0.0
            })
            .collect();
        let folded = graph
            .edges_faces
            .iter()
            .map(|fs| fs.len() == 2 && flipped[fs[0]] != flipped[fs[1]])
            .collect();
        let mut vertex_edges = vec![Vec::new(); input.positions.len()];
        for (e, ends) in input.edges.iter().enumerate() {
            vertex_edges[ends[0]].push(e);
            vertex_edges[ends[1]].push(e);
        }
        Split { folded, vertex_edges }
    }

    /// Representante (la menor cara) del grupo de `f` alrededor del vértice `v`: caras unidas
    /// por aristas de `v` que NO son pliegues plegados.
    fn vertex_group(&self, graph: &OverlayGraph, v: usize, f: usize) -> usize {
        let mut seen = vec![f];
        let mut i = 0;
        while i < seen.len() {
            let g = seen[i];
            i += 1;
            for &e in &self.vertex_edges[v] {
                if self.folded[e] {
                    continue;
                }
                let fs = &graph.edges_faces[e];
                if fs.len() == 2 && fs.contains(&g) {
                    let h = if fs[0] == g { fs[1] } else { fs[0] };
                    if !seen.contains(&h) {
                        seen.push(h);
                    }
                }
            }
        }
        seen.into_iter().min().unwrap_or(f)
    }
}

impl<'a> Context<'a> {
    fn new(
        input: &'a FlatInput,
        graph: &'a OverlayGraph,
        state: &'a LayerState,
    ) -> Result<Context<'a>, ZFieldError> {
        let (nv, ne, nf) = (input.positions.len(), input.edges.len(), input.faces.len());
        let n_cells = graph.cells_points.len();
        if state.stacks.len() != n_cells
            || graph.cells_faces.len() != n_cells
            || graph.edges_faces.len() != ne
            || graph.faces_edges.len() != nf
            || graph.segments_edges.len() != graph.segments_points.len()
        {
            return Err(ZFieldError::BadInput(
                "tamanos incoherentes entre pilas, celdas, aristas y caras",
            ));
        }
        if input.edges.iter().any(|e| e[0] >= nv || e[1] >= nv)
            || input.faces.iter().any(|f| f.iter().any(|&v| v >= nv))
            || graph.faces_edges.iter().any(|f| f.iter().any(|&e| e >= ne))
            || graph.edges_faces.iter().any(|e| e.iter().any(|&f| f >= nf))
            || graph
                .segments_points
                .iter()
                .any(|s| s[0] >= graph.points.len() || s[1] >= graph.points.len())
            || graph.cells_points.iter().any(|c| c.iter().any(|&p| p >= graph.points.len()))
        {
            return Err(ZFieldError::BadInput(
                "indices fuera de rango en el patron o en el overlay",
            ));
        }
        // Cada pila contiene exactamente las caras de su celda.
        for (c, stack) in state.stacks.iter().enumerate() {
            let mut a: Vec<usize> = stack.iter().map(|&f| f as usize).collect();
            let mut b = graph.cells_faces[c].clone();
            a.sort_unstable();
            b.sort_unstable();
            if a != b || a.iter().any(|&f| f >= nf) {
                return Err(ZFieldError::StackMismatch { cell: c });
            }
        }
        // `eps` del overlay: d / 2^eps_i con d el segmento más corto del estado plegado.
        let lines: Vec<[Pt; 2]> =
            input.edges.iter().map(|e| [input.positions[e[0]], input.positions[e[1]]]).collect();
        let d = min_line_length(&lines);
        if !(d.is_finite() && d > 0.0) {
            return Err(ZFieldError::BadInput("no hay un segmento mas corto finito y positivo"));
        }
        let mut eps = d;
        for _ in 0..graph.eps_i {
            eps *= 0.5;
        }

        let mut edge_points: Vec<Vec<usize>> = vec![Vec::new(); ne];
        for (s, es) in graph.segments_edges.iter().enumerate() {
            for &e in es {
                if e >= ne {
                    return Err(ZFieldError::BadInput("una arista de un segmento no existe"));
                }
                edge_points[e].extend_from_slice(&graph.segments_points[s]);
            }
        }
        for pts in &mut edge_points {
            pts.sort_unstable();
            pts.dedup();
        }

        // El punto de cada vértice: el más cercano entre los de sus aristas. Un vértice RECTO
        // (de grado 2, en mitad de un pliegue) no es un punto del overlay: las dos aristas
        // colineales forman UN segmento. Entonces se inserta en el segmento, con su posición
        // exacta, y en las celdas que lo bordean, para que tenga nodo y la malla siga conforme.
        let mut vertex_edges: Vec<Vec<usize>> = vec![Vec::new(); nv];
        for (e, ends) in input.edges.iter().enumerate() {
            vertex_edges[ends[0]].push(e);
            vertex_edges[ends[1]].push(e);
        }
        let mut edge_segments: Vec<Vec<usize>> = vec![Vec::new(); ne];
        for (s, es) in graph.segments_edges.iter().enumerate() {
            for &e in es {
                edge_segments[e].push(s);
            }
        }
        let mut points: Vec<Pt> = graph.points.clone();
        let mut vertex_point = vec![None; nv];
        let mut max_vertex_offset = 0.0f64;
        let mut chains: BTreeMap<usize, Vec<(f64, usize)>> = BTreeMap::new();
        let mut added_points = 0usize;
        for v in 0..nv {
            if vertex_edges[v].is_empty() {
                continue;
            }
            let pos = input.positions[v];
            let mut best: Option<(f64, usize)> = None;
            for &e in &vertex_edges[v] {
                for &p in &edge_points[e] {
                    let q = points[p];
                    let (dx, dy) = (q[0] - pos[0], q[1] - pos[1]);
                    let d2 = dx * dx + dy * dy;
                    if best.is_none_or(|(b, _)| d2 < b) {
                        best = Some((d2, p));
                    }
                }
            }
            if let Some((d2, p)) = best {
                if d2 <= eps * eps {
                    max_vertex_offset = max_vertex_offset.max(d2.sqrt());
                    vertex_point[v] = Some(p);
                    continue;
                }
            }
            // En el interior de un segmento de alguna de sus aristas.
            let mut inside: Option<(f64, usize, f64)> = None;
            for &e in &vertex_edges[v] {
                for &sg in &edge_segments[e] {
                    let [a, b] = graph.segments_points[sg];
                    let (pa, pb) = (graph.points[a], graph.points[b]);
                    let ab = [pb[0] - pa[0], pb[1] - pa[1]];
                    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
                    if len2 <= 0.0 {
                        continue;
                    }
                    let t = ((pos[0] - pa[0]) * ab[0] + (pos[1] - pa[1]) * ab[1]) / len2;
                    if !(t > 0.0 && t < 1.0) {
                        continue;
                    }
                    let (dx, dy) = (pa[0] + t * ab[0] - pos[0], pa[1] + t * ab[1] - pos[1]);
                    let d2 = dx * dx + dy * dy;
                    if inside.is_none_or(|(b, _, _)| d2 < b) {
                        inside = Some((d2, sg, t));
                    }
                }
            }
            let (d2, sg, t) = inside.ok_or(ZFieldError::MissingVertexPoint { vertex: v })?;
            if d2 > 4.0 * eps * eps {
                return Err(ZFieldError::MissingVertexPoint { vertex: v });
            }
            let id = points.len();
            points.push(pos);
            added_points += 1;
            chains.entry(sg).or_default().push((t, id));
            for &e in &graph.segments_edges[sg] {
                edge_points[e].push(id);
            }
            vertex_point[v] = Some(id);
        }
        for pts in &mut edge_points {
            pts.sort_unstable();
            pts.dedup();
        }
        for list in chains.values_mut() {
            list.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        }

        // Las celdas con los vértices insertados en sus bordes (en el sentido del recorrido).
        let mut cells = graph.cells_points.clone();
        if !chains.is_empty() {
            let mut segment_of: BTreeMap<(usize, usize), usize> = BTreeMap::new();
            for (sg, ends) in graph.segments_points.iter().enumerate() {
                segment_of.insert((ends[0].min(ends[1]), ends[0].max(ends[1])), sg);
            }
            for cell in &mut cells {
                let n = cell.len();
                let mut out = Vec::with_capacity(n + 2);
                for i in 0..n {
                    let (a, b) = (cell[i], cell[(i + 1) % n]);
                    out.push(a);
                    let Some(&sg) = segment_of.get(&(a.min(b), a.max(b))) else { continue };
                    let Some(list) = chains.get(&sg) else { continue };
                    if a == graph.segments_points[sg][0] {
                        out.extend(list.iter().map(|&(_, id)| id));
                    } else {
                        out.extend(list.iter().rev().map(|&(_, id)| id));
                    }
                }
                *cell = out;
            }
        }

        let mut point_cells: Vec<Vec<usize>> = vec![Vec::new(); points.len()];
        for (c, cycle) in cells.iter().enumerate() {
            for &p in cycle {
                if point_cells[p].last() != Some(&c) {
                    point_cells[p].push(c);
                }
            }
        }
        Ok(Context {
            input,
            graph,
            state,
            eps,
            points,
            cells,
            added_points,
            edge_points,
            vertex_point,
            point_cells,
            max_vertex_offset,
            split: None,
        })
    }
}

// ======================================================================= grafo por punto

/// Identidad de un punto de papel en un punto del overlay (orden total y estable).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum NodeKey {
    Vertex(usize),
    Crease(usize, usize),
    Border(usize, usize),
    Interior(usize, usize),
    /// Modo explotado: vértice `v`, grupo de caras de representante `g`.
    VertexGroup(usize, usize),
    /// Modo explotado: punto `p` del pliegue plegado `e`, del lado de la cara `f`.
    Side(usize, usize, usize),
}

impl NodeKey {
    fn paper(self) -> PaperRef {
        match self {
            NodeKey::Vertex(v) | NodeKey::VertexGroup(v, _) => PaperRef::Vertex(v),
            NodeKey::Crease(e, _) | NodeKey::Border(e, _) | NodeKey::Side(e, _, _) => {
                PaperRef::Crease { crease: e }
            }
            NodeKey::Interior(f, _) => PaperRef::Interior { face: f },
        }
    }
}

/// El grafo «abajo → arriba» de los nodos de UN punto del overlay.
struct PointGraph {
    /// Claves de los nodos locales, en orden.
    keys: Vec<NodeKey>,
    /// `(cara, nodo local)`, ordenado por cara.
    faces: Vec<(usize, usize)>,
    /// Aristas `(abajo, arriba)` entre nodos locales distintos.
    edges: Vec<(usize, usize)>,
}

impl PointGraph {
    fn build(ctx: &Context<'_>, p: usize) -> PointGraph {
        let g = ctx.graph;
        let mut face_set: BTreeSet<usize> = BTreeSet::new();
        for &c in &ctx.point_cells[p] {
            for &f in &ctx.state.stacks[c] {
                face_set.insert(f as usize);
            }
        }
        let key_of = |f: usize| -> NodeKey {
            if let Some(&v) = ctx.input.faces[f].iter().find(|&&v| ctx.vertex_point[v] == Some(p)) {
                if let Some(sp) = &ctx.split {
                    return NodeKey::VertexGroup(v, sp.vertex_group(g, v, f));
                }
                return NodeKey::Vertex(v);
            }
            for &e in &g.faces_edges[f] {
                if ctx.edge_points[e].binary_search(&p).is_ok() {
                    if let Some(sp) = &ctx.split {
                        if sp.folded[e] {
                            return NodeKey::Side(e, p, f);
                        }
                    }
                    return if g.edges_faces[e].len() >= 2 {
                        NodeKey::Crease(e, p)
                    } else {
                        NodeKey::Border(e, p)
                    };
                }
            }
            NodeKey::Interior(f, p)
        };
        let face_keys: Vec<(usize, NodeKey)> = face_set.iter().map(|&f| (f, key_of(f))).collect();
        let mut keys: Vec<NodeKey> = face_keys.iter().map(|&(_, k)| k).collect();
        keys.sort_unstable();
        keys.dedup();
        let faces: Vec<(usize, usize)> = face_keys
            .iter()
            .filter_map(|&(f, k)| keys.binary_search(&k).ok().map(|i| (f, i)))
            .collect();
        let local = |f: usize| -> Option<usize> {
            faces.binary_search_by_key(&f, |&(g, _)| g).ok().map(|i| faces[i].1)
        };
        let mut edges = Vec::new();
        for &c in &ctx.point_cells[p] {
            for w in ctx.state.stacks[c].windows(2) {
                if let (Some(l), Some(u)) = (local(w[0] as usize), local(w[1] as usize)) {
                    if l != u {
                        edges.push((l, u));
                    }
                }
            }
        }
        edges.sort_unstable();
        edges.dedup();
        PointGraph { keys, faces, edges }
    }

    /// Componentes fuertemente conexas (Tarjan iterativo) y camino más largo del condensado.
    fn solve(&self) -> Sccs {
        let m = self.keys.len();
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); m];
        for &(l, u) in &self.edges {
            adj[l].push(u);
        }
        let mut index = vec![usize::MAX; m];
        let mut low = vec![0usize; m];
        let mut on_stack = vec![false; m];
        let mut comp = vec![usize::MAX; m];
        let mut stack: Vec<usize> = Vec::new();
        let mut next_index = 0usize;
        let mut n_comp = 0usize;
        for root in 0..m {
            if index[root] != usize::MAX {
                continue;
            }
            // Pila de llamadas explícita: (nodo, siguiente arista por mirar).
            let mut call: Vec<(usize, usize)> = vec![(root, 0)];
            index[root] = next_index;
            low[root] = next_index;
            next_index += 1;
            stack.push(root);
            on_stack[root] = true;
            while let Some(&(v, i)) = call.last() {
                if i < adj[v].len() {
                    if let Some(top) = call.last_mut() {
                        top.1 += 1;
                    }
                    let w = adj[v][i];
                    if index[w] == usize::MAX {
                        index[w] = next_index;
                        low[w] = next_index;
                        next_index += 1;
                        stack.push(w);
                        on_stack[w] = true;
                        call.push((w, 0));
                    } else if on_stack[w] {
                        low[v] = low[v].min(index[w]);
                    }
                } else {
                    call.pop();
                    if let Some(&(parent, _)) = call.last() {
                        low[parent] = low[parent].min(low[v]);
                    }
                    if low[v] == index[v] {
                        while let Some(w) = stack.pop() {
                            on_stack[w] = false;
                            comp[w] = n_comp;
                            if w == v {
                                break;
                            }
                        }
                        n_comp += 1;
                    }
                }
            }
        }
        // Tarjan numera las componentes en orden topológico INVERSO: las aristas van de la
        // numeración mayor a la menor. Recorriéndolas de mayor a menor se propaga el camino.
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); n_comp];
        for (v, &c) in comp.iter().enumerate() {
            members[c].push(v);
        }
        let mut k_comp = vec![0u32; n_comp];
        for c in (0..n_comp).rev() {
            for &v in &members[c] {
                for &w in &adj[v] {
                    if comp[w] != c {
                        k_comp[comp[w]] = k_comp[comp[w]].max(k_comp[c] + 1);
                    }
                }
            }
        }
        let k = (0..m).map(|v| k_comp[comp[v]]).collect();
        let merged = m - n_comp;
        Sccs { k, members, merged }
    }
}

/// Resultado de [`PointGraph::solve`].
struct Sccs {
    /// Altura de cada nodo local.
    k: Vec<u32>,
    members: Vec<Vec<usize>>,
    /// Nodos que desaparecen al colapsar las componentes.
    merged: usize,
}

impl Sccs {
    /// Las caras de cada componente con varios nodos en la que alguno es un punto INTERIOR de
    /// cara (una cara que toca una capa ajena en mitad de su superficie).
    fn interior_contacts(&self, g: &PointGraph) -> Vec<Vec<usize>> {
        let mut out = Vec::new();
        for members in &self.members {
            if members.len() > 1
                && members.iter().any(|&v| matches!(g.keys[v], NodeKey::Interior(..)))
            {
                let mut faces: Vec<usize> = g
                    .faces
                    .iter()
                    .filter(|&&(_, n)| members.contains(&n))
                    .map(|&(f, _)| f)
                    .collect();
                faces.sort_unstable();
                out.push(faces);
            }
        }
        out
    }
}
