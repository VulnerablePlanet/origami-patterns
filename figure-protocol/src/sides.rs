//! La figura plegada vista por sus DOS CARAS: qué se ve por delante y por detrás.
//!
//! Sale de la figura certificada (sus capas), no de la animación: está lista en cuanto hay figura.
//! La figura trae todas las capas apiladas (cientos de miles de triángulos en un patrón grande) y
//! aquí queda, por cada lado, solo el papel que asoma: un triángulo por zona, con su color, y las
//! líneas donde termina una hoja. El coste es ordenar los triángulos una vez.

use crate::FigureMesh;
use std::collections::BTreeMap;

/// Un trozo de papel a la vista.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Patch {
    /// Puntos de [`FigureMesh::points`].
    pub points: [u32; 3],
    /// ¿Se ve el REVERSO del papel?
    pub back: bool,
    /// Capas de papel apiladas en esta zona.
    pub layers: u32,
}

/// Lo que se ve desde un lado, en las coordenadas de la figura (sin voltear: quien dibuja el lado
/// de atrás lo refleja).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SideView {
    pub patches: Vec<Patch>,
    /// Bordes de hoja y dobleces a la vista (puntos de [`FigureMesh::points`]).
    pub lines: Vec<[u32; 2]>,
}

/// Los dos lados de la figura.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sides {
    /// Como la enseña el visor 3D con el papel de frente: una cara sin voltear muestra su anverso.
    pub front: SideView,
    /// Por el lado contrario.
    pub rear: SideView,
    /// Caja de la figura `(mínimo, máximo)`.
    pub bounds: ([f64; 2], [f64; 2]),
    /// La pila más alta.
    pub most_layers: u32,
}

/// Los dos lados de `mesh`.
///
/// La figura va ESPEJADA en altura respecto a la física (el visor lo compensa al dibujar): en un
/// valle la solapa queda en `k = 0` y es la que se ve de frente. «Delante» es, pues, la capa de
/// `k` más bajo.
pub fn sides(mesh: &FigureMesh) -> Sides {
    // Cada zona lleva la MISMA triangulación en todas sus capas: las capas de un trozo son los
    // triángulos con los mismos tres puntos.
    let mut order: Vec<([u32; 3], i64, u32)> = Vec::with_capacity(mesh.triangles.len());
    for (i, t) in mesh.triangles.iter().enumerate() {
        let nodes = [t[1], t[2], t[3]].map(|n| mesh.nodes[n as usize]);
        let mut key = nodes.map(|n| n[0]);
        key.sort_unstable();
        order.push((key, nodes.iter().map(|n| i64::from(n[1])).sum(), i as u32));
    }
    order.sort_unstable();
    let mut out = Sides { bounds: bounds(&mesh.points), ..Default::default() };
    let (mut ahead, mut behind) = (Vec::new(), Vec::new());
    for zone in order.chunk_by(|a, b| a.0 == b.0) {
        let layers = zone.len() as u32;
        out.most_layers = out.most_layers.max(layers);
        for (list, pick) in [(&mut ahead, zone.first()), (&mut behind, zone.last())] {
            if let Some(&(_, _, i)) = pick {
                list.push((i, layers));
            }
        }
    }
    out.front = view(mesh, &ahead, false);
    out.rear = view(mesh, &behind, true);
    out
}

fn view(mesh: &FigureMesh, shown: &[(u32, u32)], from_behind: bool) -> SideView {
    let flipped = |face: u32| mesh.face_flipped.get(face as usize).copied().unwrap_or(false);
    let mut patches = Vec::with_capacity(shown.len());
    // arista (dos puntos) -> los trozos que la tocan: (nodos de la arista, cara)
    let mut edges: BTreeMap<[u32; 2], Vec<([u32; 2], u32)>> = BTreeMap::new();
    for &(i, layers) in shown {
        let [face, a, b, c] = mesh.triangles[i as usize];
        let n = [a, b, c];
        let point = |n: u32| mesh.nodes[n as usize][0];
        patches.push(Patch { points: n.map(point), back: flipped(face) != from_behind, layers });
        for k in 0..3 {
            let mut e = [n[k], n[(k + 1) % 3]];
            e.sort_unstable_by_key(|&n| (point(n), n));
            edges.entry(e.map(point)).or_default().push((e, face));
        }
    }
    let lines = edges
        .into_iter()
        .filter(|(_, users)| match users[..] {
            // la misma hoja sigue al otro lado: la misma cara, o dos caras unidas sin doblar
            [(e, f), (g, h)] => f != h && !(e == g && flipped(f) == flipped(h)),
            _ => true,
        })
        .map(|(points, _)| points)
        .collect();
    SideView { patches, lines }
}

fn bounds(points: &[[f64; 2]]) -> ([f64; 2], [f64; 2]) {
    let start = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let (lo, hi) = points.iter().fold(start, |(lo, hi), p| {
        ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])])
    });
    if lo[0] <= hi[0] {
        (lo, hi)
    } else {
        ([0.0; 2], [0.0; 2])
    }
}
