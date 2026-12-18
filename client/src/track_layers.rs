//! Qué capa de la pila es cada triángulo de la pista y cuántas capas tiene su región (cambio
//! `color-y-sombreado-3d`). Puro: de la figura certificada y la pista a un número de capa y una
//! cuenta de capas por triángulo.
//!
//! # Cuándo se calcula
//!
//! Es trabajo OPCIONAL: lo pide [`crate::layers_job`] bajo demanda y en segundo plano, nunca en el
//! camino de la barra. Los modos «Número de capas por color» y «Densidad de capas» pintan con
//! `counts` (la cuenta de capas de la región, igual por los dos lados del papel); `per_triangle`
//! (la posición en la pila) queda disponible pero ya no se pinta.
//!
//! # De dónde sale el dato (no se deduce de ningún color)
//!
//! La figura trae, por triángulo, sus tres nodos `(punto, k)` con `z = k·grosor`: el `k` es el
//! orden REAL de apilado que calculó el motor. La malla de la pista (`engine::fold_track`) nace de
//! esos mismos triángulos (cada triángulo de la figura es una celda; si hace falta se subdivide),
//! con el mismo índice de cara. Así que a cada triángulo de la pista le toca el triángulo de la
//! figura de SU cara que lo contiene, medido en la figura plegada (el último fotograma de la
//! pista ES la figura).
//!
//! # Qué cuenta como «capa n»
//!
//! La n-ésima capa CONTANDO DESDE ABAJO en la región donde está ese triángulo (la pila que forman
//! las caras apiladas sobre los mismos puntos), «abajo» tal como se ve en pantalla. Una región con
//! 3 capas pinta 1, 2 y 3 aunque otra de la figura tenga 6. El máximo real de la figura es
//! `stats.max_stack`.

use std::collections::{BTreeMap, HashMap};

use figure_protocol::FigureMesh;

use crate::track_view::TrackPose;
use engine::fold_track::FoldTrack;

/// Capa de cada triángulo de la pista y el máximo real.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackLayers {
    /// Capa (1 = la de más abajo de su región) de cada triángulo de la pista; 0 = sin dato.
    pub per_triangle: Vec<u32>,
    /// Capas de la región de cada triángulo de la pista (la pila de caras sobre esos puntos en la
    /// figura final, el dato de la celda del overlay); 0 = sin dato. Es la cuenta que usa
    /// «Densidad de capas»; no depende de qué sea «abajo» en pantalla.
    pub counts: Vec<u32>,
    /// El mayor número de capas de una región.
    pub max: u32,
    /// La cuenta de cada hito de la pista (cambio `capas-por-pliegue`): lo que se pinta con la
    /// barra. Vacío hasta que el trabajo de fondo ([`crate::layers_job`]) los calcula.
    pub steps: crate::layer_steps::LayerSteps,
}

/// Para cada triángulo de la figura: `(posición contando desde la k más baja, capas de su región)`.
///
/// La región es la terna de PUNTOS del triángulo (el motor triangula cada celda una vez y la replica
/// en cada capa de su pila). Se cuentan CARAS distintas, no triángulos. Un nodo fuera de rango da
/// `(1, 1)`: la malla viene de un cable.
pub fn figure_layer_ranks(mesh: &FigureMesh) -> Vec<(u32, u32)> {
    let key_of = |tri: &[u32; 4]| -> Option<[u32; 3]> {
        let mut k = [0_u32; 3];
        for (slot, &n) in k.iter_mut().zip(&tri[1..]) {
            *slot = mesh.nodes.get(n as usize)?[0];
        }
        k.sort_unstable();
        Some(k)
    };
    // Los tres nodos de un triángulo NO comparten k (cada nodo lleva el k de su cara en SU punto,
    // y las pilas de los puntos vecinos difieren): la altura de la cara es la suma de los tres,
    // que ordena igual que cualquier esquina porque las capas de una región no se cruzan.
    let height_of = |tri: &[u32; 4]| -> Option<u32> {
        let mut sum = 0_u32;
        for &n in &tri[1..] {
            sum = sum.checked_add(mesh.nodes.get(n as usize)?[1])?;
        }
        Some(sum)
    };
    // Región -> (cara -> su k): cada cara cuenta una vez por región.
    let mut stacks: BTreeMap<[u32; 3], BTreeMap<u32, u32>> = BTreeMap::new();
    for tri in &mesh.triangles {
        if let (Some(key), Some(k)) = (key_of(tri), height_of(tri)) {
            stacks.entry(key).or_default().insert(tri[0], k);
        }
    }
    mesh.triangles
        .iter()
        .map(|tri| {
            let (Some(key), Some(k)) = (key_of(tri), height_of(tri)) else { return (1, 1) };
            let Some(stack) = stacks.get(&key) else { return (1, 1) };
            let below = stack.iter().filter(|&(&f, &kf)| (kf, f) < (k, tri[0])).count();
            (below as u32 + 1, stack.len().max(1) as u32)
        })
        .collect()
}

/// «Abajo» tal como se ve: ¿la k mayor queda MÁS ALTA en pantalla? (El visor espeja z, ver
/// [`TrackPose::render`]; si la k mayor quedara más baja, el orden de las capas se invierte.)
pub fn top_is_high_k(pose: &TrackPose, thickness: f64) -> bool {
    thickness <= 0.0 || pose.render([0.0, 0.0, thickness]).y >= pose.render([0.0, 0.0, 0.0]).y
}

/// ¿Un triángulo de la figura (esquinas `c`, en el plano plegado) contiene el punto `p`?
fn contains(c: &[[f64; 2]; 3], p: [f64; 2]) -> bool {
    let side =
        |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let s = [side(c[0], c[1]), side(c[1], c[2]), side(c[2], c[0])];
    let tol = 1e-9;
    s.iter().all(|&v| v >= -tol) || s.iter().all(|&v| v <= tol)
}

/// La capa de cada triángulo de `track`. `mesh` es la figura de la que salió y `pose` la conversión
/// al visor (de ella sale qué es «abajo» en pantalla). Un triángulo sin triángulo de figura que lo
/// contenga queda en 0.
pub fn track_layers(track: &FoldTrack, pose: &TrackPose, mesh: &FigureMesh) -> TrackLayers {
    let ranks = figure_layer_ranks(mesh);
    let max = ranks.iter().map(|&(_, count)| count).max().unwrap_or(0);
    let top_is_high_k = top_is_high_k(pose, mesh.thickness);
    // Esquinas de cada triángulo de la figura, agrupados por cara.
    let corners = |tri: &[u32; 4]| -> Option<[[f64; 2]; 3]> {
        let mut c = [[0.0; 2]; 3];
        for (slot, &n) in c.iter_mut().zip(&tri[1..]) {
            *slot = *mesh.points.get(mesh.nodes.get(n as usize)?[0] as usize)?;
        }
        Some(c)
    };
    type FaceTriangles = Vec<(usize, [[f64; 2]; 3])>;
    let mut by_face: HashMap<u32, FaceTriangles> = HashMap::new();
    for (i, tri) in mesh.triangles.iter().enumerate() {
        if let Some(c) = corners(tri) {
            by_face.entry(tri[0]).or_default().push((i, c));
        }
    }
    let (per_triangle, counts): (Vec<u32>, Vec<u32>) = if track.frame_count() == 0 {
        (vec![0; track.triangles.len()], vec![0; track.triangles.len()])
    } else {
        // El último fotograma de la pista ES la figura: sus x, y están en el plano plegado.
        let last = track.frame(track.frame_count() - 1);
        track
            .triangles
            .iter()
            .zip(&track.tri_face)
            .map(|(tri, face)| {
                let at =
                    |i: u32| [f64::from(last[3 * i as usize]), f64::from(last[3 * i as usize + 1])];
                let (a, b, c) = (at(tri[0]), at(tri[1]), at(tri[2]));
                let centroid = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0];
                let Some(candidates) = by_face.get(face) else { return (0, 0) };
                let hit = candidates.iter().find(|(_, c)| contains(c, centroid)).or_else(|| {
                    // Fuera por redondeo: el más cercano de la cara.
                    let dist = |c: &[[f64; 2]; 3]| {
                        let m = [
                            (c[0][0] + c[1][0] + c[2][0]) / 3.0,
                            (c[0][1] + c[1][1] + c[2][1]) / 3.0,
                        ];
                        (m[0] - centroid[0]).powi(2) + (m[1] - centroid[1]).powi(2)
                    };
                    candidates.iter().min_by(|x, y| dist(&x.1).total_cmp(&dist(&y.1)))
                });
                let Some(&(i, _)) = hit else { return (0, 0) };
                let (rank, count) = ranks[i];
                (if top_is_high_k { rank } else { count + 1 - rank }, count)
            })
            .unzip()
    };
    TrackLayers { per_triangle, counts, max, steps: Default::default() }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use editor_core::generators;
    use figure_protocol::{
        run_job_and_track, FigureRequest, FigureVerdict, TrackRequest, PROTOCOL,
    };
    use std::collections::BTreeSet;

    /// Una figura a mano: cada triángulo `(cara, k, puntos)`; los nodos son `(punto, k)`.
    fn stacked(tris: &[(u32, u32, [u32; 3])]) -> FigureMesh {
        let mut nodes = Vec::new();
        let mut triangles = Vec::new();
        for &(face, k, pts) in tris {
            let mut ids = [0_u32; 3];
            for (slot, p) in ids.iter_mut().zip(pts) {
                *slot = nodes.len() as u32;
                nodes.push([p, k]);
            }
            triangles.push([face, ids[0], ids[1], ids[2]]);
        }
        FigureMesh {
            thickness: 0.1,
            points: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]],
            nodes,
            triangles,
            face_flipped: vec![false; 8],
            notes: vec![],
            stats: Default::default(),
            bar_strain: None,
        }
    }

    /// Figura y pista reales de un documento.
    pub(crate) fn real(doc: editor_core::document::EditorDocument) -> (FigureMesh, FoldTrack) {
        let cp = doc.to_crease_pattern().unwrap();
        let req = TrackRequest {
            figure: FigureRequest {
                protocol: PROTOCOL,
                job: 1,
                cp,
                work_cap: None,
                thickness: None,
            },
            track: Default::default(),
        };
        let out = run_job_and_track(&req, |_| {}, |_| {}, || true).expect("sin cancelar");
        let FigureVerdict::Figure(mesh) = out.report.verdict else { panic!("debe dar figura") };
        (*mesh, out.track.expect("hay pista"))
    }

    /// GARANTIZA: el rango sale del k REAL (no del orden de los triángulos): con las caras dadas
    /// en desorden, la de k más bajo es la capa 1; una cara partida en dos triángulos cuenta una
    /// vez; y una región con una sola capa es `(1, 1)`.
    #[test]
    fn rank_follows_the_real_k_not_the_order_of_the_triangles() {
        // Región {0,1,2}: caras 5 (k=3), 7 (k=0), 6 (k=2) en desorden. Región {1,3,2}: solo la 5.
        let m =
            stacked(&[(5, 3, [0, 1, 2]), (7, 0, [0, 1, 2]), (6, 2, [2, 0, 1]), (5, 3, [1, 3, 2])]);
        assert_eq!(figure_layer_ranks(&m), vec![(3, 3), (1, 3), (2, 3), (1, 1)]);
        // Una cara subdividida (dos triángulos de la misma región y la misma cara): una capa.
        let m = stacked(&[(0, 0, [0, 1, 2]), (0, 0, [0, 1, 2]), (1, 1, [0, 1, 2])]);
        assert_eq!(figure_layer_ranks(&m), vec![(1, 2), (1, 2), (2, 2)]);
        // Un nodo fuera de rango no entra en pánico.
        let mut m = stacked(&[(0, 0, [0, 1, 2])]);
        m.triangles.push([0, 0, 1, 99]);
        assert_eq!(figure_layer_ranks(&m)[1], (1, 1));
    }

    /// GARANTIZA, sobre figuras REALES: cada triángulo de la pista recibe una capa, la capa nunca
    /// pasa del máximo, y el máximo es el `max_stack` que calculó el motor.
    #[test]
    fn every_track_triangle_gets_a_layer_and_the_max_is_the_engines() {
        for doc in [
            generators::waterbomb(3, 1.0).unwrap(),
            generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap(),
        ] {
            let (mesh, track) = real(doc);
            let pose = TrackPose::of(&track).unwrap();
            let layers = track_layers(&track, &pose, &mesh);
            assert_eq!(layers.per_triangle.len(), track.triangles.len());
            assert!(layers.per_triangle.iter().all(|&l| l >= 1), "triangulos sin capa");
            assert_eq!(layers.max, mesh.stats.max_stack, "max_stack del motor");
            assert!(layers.max >= 2);
            assert!(layers.per_triangle.iter().all(|&l| l <= layers.max));
            // La cuenta de la región de cada triángulo (la que usa «Densidad de capas»): una por
            // triángulo, nunca por debajo de su capa ni por encima del máximo, y el máximo sale.
            assert_eq!(layers.counts.len(), track.triangles.len());
            assert!(layers.counts.iter().all(|&c| (1..=layers.max).contains(&c)));
            assert_eq!(layers.counts.iter().copied().max(), Some(layers.max));
            for (rank, count) in layers.per_triangle.iter().zip(&layers.counts) {
                assert!(rank <= count, "capa {rank} de una región de {count}");
            }
        }
    }

    /// GARANTIZA: sin fotogramas (pista vacía) no hay cuenta de ningún triángulo: ceros, que la
    /// densidad trata como 1 capa en vez de inventar.
    #[test]
    fn a_track_without_frames_has_no_counts() {
        let (mesh, mut track) = real(generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap());
        let pose = TrackPose::of(&track).unwrap();
        track.frames.clear();
        track.fold_t.clear();
        track.arc.clear();
        let layers = track_layers(&track, &pose, &mesh);
        assert_eq!(layers.counts, vec![0; track.triangles.len()]);
    }

    /// GARANTIZA (el sentido «abajo»): en la figura TAL COMO SE VE, de dos triángulos apilados
    /// sobre el mismo punto el de número de capa mayor queda más alto. Si el espejo de z de la
    /// conversión al visor se invirtiera, la leyenda «capa 1 (abajo)» mentiría y este test lo caza.
    #[test]
    fn higher_layer_numbers_are_higher_on_screen() {
        for doc in [
            generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap(),
            generators::waterbomb(3, 1.0).unwrap(),
        ] {
            let (mesh, track) = real(doc);
            let pose = TrackPose::of(&track).unwrap();
            // La figura tal como se pinta: cada nodo en `pose.render([x, y, k·grosor])`. (El último
            // fotograma de la pista NO sirve para medir alturas: un nodo de la malla de la pista es
            // un solo punto del papel y no puede estar a dos alturas a la vez.)
            let top = top_is_high_k(&pose, mesh.thickness);
            let ranks = figure_layer_ranks(&mesh);
            let layer_of = |i: usize| if top { ranks[i].0 } else { ranks[i].1 + 1 - ranks[i].0 };
            // Triángulos apilados = misma terna de puntos. Se comparan SUS nodos en cada punto
            // compartido: el de la capa mayor debe quedar más alto en pantalla.
            let key = |t: &[u32; 4]| {
                let mut k = [0_u32; 3];
                for (s, &n) in k.iter_mut().zip(&t[1..]) {
                    *s = mesh.nodes[n as usize][0];
                }
                k.sort_unstable();
                k
            };
            let height_at = |t: &[u32; 4], point: u32| -> Option<f32> {
                let n = t[1..].iter().find(|&&n| mesh.nodes[n as usize][0] == point)?;
                let [pt, k] = mesh.nodes[*n as usize];
                let [x, y] = mesh.points[pt as usize];
                Some(pose.render([x, y, f64::from(k) * mesh.thickness]).y)
            };
            let (mut checked, mut wrong) = (0, 0);
            for (i, a) in mesh.triangles.iter().enumerate() {
                for (j, b) in mesh.triangles.iter().enumerate() {
                    if layer_of(i) >= layer_of(j) || key(a) != key(b) {
                        continue;
                    }
                    for &n in &a[1..] {
                        let point = mesh.nodes[n as usize][0];
                        if let (Some(ya), Some(yb)) = (height_at(a, point), height_at(b, point)) {
                            checked += 1;
                            // Igual es legítimo: en un pliegue las dos caras comparten el nodo.
                            if ya > yb {
                                wrong += 1;
                            }
                        }
                    }
                }
            }
            assert!(checked >= 10, "se compararon pocos nodos: {checked}");
            assert_eq!(wrong, 0, "{wrong} de {checked} nodos con la capa mayor mas baja");
        }
    }

    /// GARANTIZA: dentro de una región de una figura real las alturas de sus caras (suma de los k
    /// de sus nodos) son todas distintas: sin empates el rango «n-ésima desde abajo» está bien
    /// definido.
    #[test]
    fn faces_in_a_stack_have_distinct_heights() {
        let (mesh, _) = real(generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap());
        let mut stacks: BTreeMap<[u32; 3], Vec<(u32, u32)>> = BTreeMap::new();
        for t in &mesh.triangles {
            let mut key = [0_u32; 3];
            for (s, &n) in key.iter_mut().zip(&t[1..]) {
                *s = mesh.nodes[n as usize][0];
            }
            key.sort_unstable();
            let h: u32 = t[1..].iter().map(|&n| mesh.nodes[n as usize][1]).sum();
            stacks.entry(key).or_default().push((t[0], h));
        }
        for (key, members) in &stacks {
            let faces: BTreeSet<u32> = members.iter().map(|m| m.0).collect();
            let heights: BTreeSet<u32> = members.iter().map(|m| m.1).collect();
            assert_eq!(faces.len(), heights.len(), "region {key:?}: {members:?}");
        }
    }

    /// La grulla del repo (le faltan los 7 pliegues de la segunda ala) con su figura y su pista.
    pub(crate) fn crane() -> (FigureMesh, FoldTrack) {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../figure-protocol/tests/fixtures/crane.fold"
        ))
        .unwrap();
        let cp = formats::fold::from_fold(&text).unwrap().cp;
        let req = TrackRequest {
            figure: FigureRequest {
                protocol: PROTOCOL,
                job: 1,
                cp,
                work_cap: None,
                thickness: None,
            },
            track: Default::default(),
        };
        let out = run_job_and_track(&req, |_| {}, |_| {}, || true).expect("sin cancelar");
        let FigureVerdict::Figure(mesh) = out.report.verdict else { panic!("debe dar figura") };
        (*mesh, out.track.expect("hay pista"))
    }

    /// GARANTIZA, con la grulla (la numeración canónica del protocolo traduce índices de cara):
    /// la capa de cada triángulo de la pista sigue el orden REAL de alturas del último fotograma
    /// de la pista (z = k·grosor) entre los triángulos apilados sobre el mismo centroide. Si los
    /// índices de cara de la pista y de la figura se cruzaran, habría pares contradictorios.
    #[test]
    fn the_crane_layers_follow_the_real_heights_of_the_track() {
        let (mesh, track) = crane();
        let pose = TrackPose::of(&track).unwrap();
        let layers = track_layers(&track, &pose, &mesh);
        let last = track.frame(track.frame_count() - 1);
        let top = top_is_high_k(&pose, mesh.thickness);
        let mut groups: BTreeMap<(i64, i64), Vec<(f32, u32)>> = BTreeMap::new();
        for (i, t) in track.triangles.iter().enumerate() {
            let mean = |c: usize| (0..3).map(|j| last[3 * t[j] as usize + c]).sum::<f32>() / 3.0;
            let key = ((mean(0) * 1e5).round() as i64, (mean(1) * 1e5).round() as i64);
            groups.entry(key).or_default().push((mean(2), layers.per_triangle[i]));
        }
        let (mut checked, mut wrong) = (0, 0);
        for pile in groups.values_mut() {
            pile.sort_by(|a, b| a.0.total_cmp(&b.0));
            for pair in pile.windows(2).filter(|w| (w[1].0 - w[0].0).abs() > 1e-7) {
                checked += 1;
                let ordered = if top { pair[0].1 <= pair[1].1 } else { pair[0].1 >= pair[1].1 };
                wrong += usize::from(!ordered);
            }
        }
        assert!(layers.per_triangle.iter().all(|&l| l >= 1), "triángulos sin capa");
        assert!(checked > 500, "se compararon pocos pares: {checked}");
        assert_eq!(wrong, 0, "{wrong} de {checked} pares con la capa contraria a su altura");
    }

    /// GARANTIZA, con la grulla, el diseño de «Número de capas por color»: el color sale de la
    /// CUENTA de capas de la región (`counts`), que no depende de qué lado se mire, y reparte
    /// MÁS de cinco niveles distintos con otros tantos colores. (El diagnóstico anterior: con la
    /// capa «contando desde abajo» el reverso mostraba siempre la capa 1, un solo color; la
    /// simetría de los dos lados la garantiza `appearance`.)
    #[test]
    fn the_crane_layer_counts_tell_more_than_five_levels_apart() {
        let (mesh, track) = crane();
        let pose = TrackPose::of(&track).unwrap();
        let layers = track_layers(&track, &pose, &mesh);
        let distinct_counts: BTreeSet<u32> = layers.counts.iter().copied().collect();
        assert!(distinct_counts.len() >= 8, "la grulla reparte niveles: {distinct_counts:?}");
        let colors: BTreeSet<[u8; 3]> =
            layers.counts.iter().map(|&n| crate::appearance::layer_color(n, layers.max)).collect();
        assert!(colors.len() > 5, "más de cinco colores distintos: {}", colors.len());
    }
}

/// MEDIDA (no es una puerta; cambio `capas-bajo-demanda`): cuánto cuesta el trabajo de capas del
/// cliente frente al resto de lo que cuelga de la pista, con la grulla del repo y GenericMan16 (si
/// está en `ORIGAMI_FOLD_DIR` o en la carpeta de siempre). Build DEBUG; se lanza a mano:
/// `cargo test -p client -j 2 --lib measure_layer_work -- --ignored --nocapture`.
#[cfg(test)]
mod measure_layer_work {
    use super::*;
    use figure_protocol::{
        run_job_and_track, FigureRequest, FigureVerdict, TrackRequest, PROTOCOL,
    };
    use std::time::Instant;

    fn load(path: &str) -> Option<(engine::cp::CreasePattern, FigureMesh, FoldTrack, f64)> {
        let text = std::fs::read_to_string(path).ok()?;
        let cp = formats::fold::from_fold(&text).unwrap().cp;
        let req = TrackRequest {
            figure: FigureRequest {
                protocol: PROTOCOL,
                job: 1,
                cp: cp.clone(),
                work_cap: None,
                thickness: None,
            },
            track: Default::default(),
        };
        let t = Instant::now();
        let out = run_job_and_track(&req, |_| {}, |_| {}, || true).expect("sin cancelar");
        let secs = t.elapsed().as_secs_f64();
        let FigureVerdict::Figure(mesh) = out.report.verdict else { return None };
        Some((cp, *mesh, out.track?, secs))
    }

    fn ms(t: Instant) -> f64 {
        t.elapsed().as_secs_f64() * 1000.0
    }

    #[test]
    #[ignore = "medida de rendimiento, se lanza a mano (GenericMan16 tarda minutos)"]
    fn measure_layer_work() {
        let crane =
            concat!(env!("CARGO_MANIFEST_DIR"), "/../figure-protocol/tests/fixtures/crane.fold")
                .to_owned();
        let corpus = std::env::var("ORIGAMI_FOLD_DIR")
            .unwrap_or_else(|_| r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0".into());
        let gm = format!("{corpus}/genericman16.fold");
        for (name, path) in [("grulla", crane), ("genericman16", gm)] {
            let Some((cp, mesh, track, secs)) = load(&path) else {
                println!("{name}: sin figura/pista");
                continue;
            };
            let pose = TrackPose::of(&track).unwrap();
            println!(
                "== {name}: pista (motor, fuera de alcance) {secs:.2} s; {} triangulos de pista, {} de figura, {} fotogramas",
                track.triangles.len(),
                mesh.triangles.len(),
                track.frame_count()
            );
            let t = Instant::now();
            let tris = crate::track_view::triangle_indices(&track);
            println!("triangle_indices      {:8.2} ms", ms(t));
            let t = Instant::now();
            let creases = crate::track_view::crease_edges(&track, &cp);
            println!("crease_edges          {:8.2} ms", ms(t));
            let t = Instant::now();
            let _ = crate::paper_grain::grain_uvs(&track, &tris);
            println!("grain_uvs             {:8.2} ms", ms(t));
            let t = Instant::now();
            let _ = crate::pattern_lines::edge_triangles(&tris, &creases);
            println!("edge_triangles        {:8.2} ms", ms(t));
            let t = Instant::now();
            let _ = figure_layer_ranks(&mesh);
            println!("figure_layer_ranks    {:8.2} ms", ms(t));
            let t = Instant::now();
            let mut l = track_layers(&track, &pose, &mesh);
            println!("track_layers (total)  {:8.2} ms  (max {} capas)", ms(t), l.max);
            // El coste de la cuenta de cada hito (cambio `capas-por-pliegue`): el máximo y el total.
            let (mut worst, mut total, mut skipped) = (0.0_f64, 0.0_f64, 0);
            let frames = crate::layer_steps::step_frames(&track);
            let mut steps = Vec::with_capacity(frames.len());
            for &(frame, u) in &frames {
                let t = Instant::now();
                let counts = crate::layer_steps::flat_frame_counts(
                    &track,
                    frame,
                    mesh.thickness,
                    mesh.stats.max_stack,
                );
                let took = ms(t);
                worst = worst.max(took);
                total += took;
                skipped += usize::from(counts.is_none());
                steps.push(counts.map(|counts| crate::layer_steps::LayerStep { u, counts }));
            }
            // La densidad por fotograma de más abajo se mide con los escalones de verdad.
            l.steps = crate::layer_steps::LayerSteps::from_optional(steps);
            println!(
                "flat_frame_counts: {} hitos, maximo {worst:8.2} ms, total {total:8.2} ms, {skipped} sin pasar la guarda",
                frames.len()
            );
            let t = Instant::now();
            let _ = crate::track_systems::TrackCache::build(1, &track, Some(&cp), Some(&mesh));
            println!("TrackCache::build (ya sin capas) {:8.2} ms", ms(t));
            let t = Instant::now();
            let _ = crate::appearance::layer_counts(&mesh);
            println!("layer_counts (figura)  {:8.2} ms", ms(t));
            let app = crate::appearance::RenderAppearance::at_startup();
            let t = Instant::now();
            let _ = crate::appearance::figure_side_buffers(
                &mesh,
                &pose,
                &app,
                crate::appearance::ViewMode::LayerDensity,
            );
            println!("figure_side_buffers(densidad, figura al 100 %) {:8.2} ms", ms(t));
            // Coste por fotograma del papel de la pista (lo que paga la barra al arrastrar).
            let mut positions = Vec::new();
            let (mut sp, mut sn) = (Vec::new(), Vec::new());
            let n = 50;
            let t = Instant::now();
            for i in 0..n {
                let bar = f64::from(i) / f64::from(n);
                crate::track_view::frame_positions_into(&track, &pose, bar, &mut positions);
                crate::fold_model::fill_flat_shaded(&tris, &positions, &mut sp, &mut sn);
            }
            println!(
                "fotograma de la barra (posiciones + normales) {:8.3} ms/fotograma",
                ms(t) / f64::from(n)
            );
            // el sombreado SUAVE (normales por cara del patrón): construir los grupos, una vez
            // por pista, y su coste por fotograma frente al plano
            let t = Instant::now();
            let hard: Vec<(usize, usize)> = creases
                .iter()
                .filter(|e| e.assignment != engine::cp::CreaseAssignment::Border)
                .map(|e| (e.a as usize, e.b as usize))
                .collect();
            let groups = crate::fold_model::smooth_groups(&tris, &hard);
            println!("smooth_groups         {:8.2} ms", ms(t));
            let (mut flat_ms, mut smooth_ms, mut acc) = (0.0, 0.0, Vec::new());
            for i in 0..n {
                let bar = f64::from(i) / f64::from(n);
                crate::track_view::frame_positions_into(&track, &pose, bar, &mut positions);
                let t = Instant::now();
                crate::fold_model::fill_flat_shaded(&tris, &positions, &mut sp, &mut sn);
                flat_ms += ms(t);
                let t = Instant::now();
                crate::fold_model::fill_smooth_shaded(
                    &tris, &positions, &groups, &mut acc, &mut sp, &mut sn,
                );
                smooth_ms += ms(t);
            }
            println!(
                "normales por fotograma: planas {:8.3} ms, suaves {:8.3} ms",
                flat_ms / f64::from(n),
                smooth_ms / f64::from(n)
            );
            let lut = crate::layer_shading::DensityLut::new(app.layer_base);
            let (mut a, mut b) = (Vec::new(), Vec::new());
            let normals = sn.clone();
            let t = Instant::now();
            for i in 0..n {
                crate::layer_shading::density_colors_into(
                    &mut a,
                    &mut b,
                    &normals,
                    &lut,
                    Some(&l.steps),
                    f64::from(i) / f64::from(n),
                );
            }
            println!(
                "densidad por fotograma (recolorear)          {:8.3} ms/fotograma",
                ms(t) / f64::from(n)
            );
        }
    }
}
