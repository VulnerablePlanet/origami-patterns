//! Figura final (cambio `estado-plano-con-capas`, F2-A): z por punto del overlay sobre los
//! patrones generados (CI) y sobre el corpus local (`#[ignore]`).
//!
//! * Los patrones GENERADOS (waterbomb 3 y 5, Miura, acordeón, tree_star 5) corren siempre:
//!   figura sin autointersecciones, capas en orden estricto, un nodo por vértice.
//! * El corpus de terceros (Bookman, GenericMan16 en `ORIGAMI_FOLD_DIR`) y los ejemplos de
//!   Flat-Folder (`FF_EXAMPLES_DIR`) NUNCA están en el repositorio: `#[ignore]`, con salto y
//!   mensaje si faltan. Imprimen para cada patrón nodos, ply, Steiner, pellizcos, error de
//!   vértice y el «afilado» (pendiente de las aristas de la malla).

use editor_core::generators;
use engine::ccd::{self_intersects, CollisionMesh};
use engine::cp::CreasePattern;
use engine::flat_figure::{
    build_flat_figure, build_flat_figure_with, certify_figure, figure_bar_strain, paper_thickness,
    verify_strata, FigureOptions, FlatFigure, ZNote,
};
use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
use engine::flat_layers::state::LayerState;
use nalgebra::Point3;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Instant;

#[path = "../../editor-core/tests/support/miura_mal_asignado.rs"]
mod miura_support;
use miura_support::miura_mal_asignado;

fn cp_of(
    doc: Result<editor_core::document::EditorDocument, generators::GeneratorError>,
    what: &str,
) -> CreasePattern {
    doc.unwrap_or_else(|e| panic!("{what}: {e}"))
        .to_crease_pattern()
        .unwrap_or_else(|e| panic!("{what} no planariza: {e}"))
}

/// Capas y figura de un patrón. `Err` con el motivo si no hay figura.
struct Outcome {
    fig: FlatFigure,
    state: LayerState,
    f012_secs: f64,
    f2_secs: f64,
}

fn figure_of(cp: &CreasePattern) -> Result<Outcome, String> {
    let t0 = Instant::now();
    let solved = match solve_flat_layers(cp, &LayerParams::default()) {
        Ok(FlatLayers::Solved(s)) => s,
        Ok(FlatLayers::Unsatisfiable(u)) => return Err(format!("Unsatisfiable {u:?}")),
        Ok(FlatLayers::TooHard { .. }) => return Err("TooHard".into()),
        Err(e) => return Err(format!("{e:?}").chars().take(80).collect()),
    };
    let t1 = Instant::now();
    let thickness = paper_thickness(cp);
    let fig = build_flat_figure(solved.input(), solved.graph(), &solved.state, thickness)
        .map_err(|e| format!("sin figura: {e:?}").chars().take(120).collect::<String>())?;
    Ok(Outcome {
        fig,
        state: solved.state.clone(),
        f012_secs: (t1 - t0).as_secs_f64(),
        f2_secs: t1.elapsed().as_secs_f64(),
    })
}

fn mesh_of(fig: &FlatFigure) -> (CollisionMesh, Vec<Point3<f64>>) {
    let pos = fig.positions_3d();
    let flat: Vec<Point3<f64>> = pos.iter().map(|p| Point3::new(p.x, p.y, 0.0)).collect();
    let tris: Vec<[usize; 3]> = fig.triangles.iter().map(|t| t.nodes.map(|n| n as usize)).collect();
    (CollisionMesh::from_triangles(tris, &flat), pos)
}

/// Violaciones del orden de capas, con la verificación de la biblioteca (`verify_strata`).
fn strata_violations(fig: &FlatFigure, state: &LayerState) -> usize {
    verify_strata(fig, state).len()
}

/// Pendientes `|Δz| / longitud horizontal` de las aristas de la malla (cada arista una vez).
fn slopes(fig: &FlatFigure) -> (Vec<f64>, f64) {
    let mut seen: BTreeSet<(u32, u32)> = BTreeSet::new();
    let mut out = Vec::new();
    let mut d_min = f64::INFINITY;
    for t in &fig.triangles {
        for i in 0..3 {
            let (a, b) = (t.nodes[i], t.nodes[(i + 1) % 3]);
            if !seen.insert((a.min(b), a.max(b))) {
                continue;
            }
            let (na, nb) = (fig.nodes[a as usize], fig.nodes[b as usize]);
            let (pa, pb) = (fig.points[na.point as usize], fig.points[nb.point as usize]);
            let len = ((pb[0] - pa[0]).powi(2) + (pb[1] - pa[1]).powi(2)).sqrt();
            if len <= 0.0 {
                continue;
            }
            d_min = d_min.min(len);
            let dz = f64::from(na.k.abs_diff(nb.k)) * fig.thickness;
            out.push(dz / len);
        }
    }
    out.sort_by(|a, b| a.total_cmp(b));
    (out, d_min)
}

fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[((sorted.len() - 1) as f64 * q) as usize]
}

/// La línea del informe de un patrón.
fn report(name: &str, o: &Outcome, cp: &CreasePattern) -> String {
    let f = &o.fig;
    let s = &f.stats;
    let (mesh, pos) = mesh_of(f);
    let intersects = self_intersects(&mesh, &pos);
    let bad = strata_violations(f, &o.state);
    let (sl, d_min) = slopes(f);
    let over1 = sl.iter().filter(|&&x| x > 1.0).count() as f64 / sl.len().max(1) as f64;
    let interior = f.notes.iter().filter(|n| matches!(n, ZNote::InteriorContact { .. })).count();
    let vertex_err =
        (0..cp.vertices.len()).filter_map(|v| f.vertex_z(v)).fold(0.0f64, |m, z| m.max(z.abs()));
    format!(
        "{name}: caras {} nodos {} tris {} ply(max caras en punto) {} pila max {} k max {} \
         k vertice max {} steiner {} pellizcos {} (interior {interior}) vertices anadidos {} \
         celdas vacias {} | self_intersects {intersects} estratos_malos {bad} | error de \
         vertice max {:.3e} = {:.1} esc. (cota ply·eps = {:.3e}) offset {:.2e} | pendiente max \
         {:.2} p50 {:.3} p90 {:.2} p99 {:.2} >1: {:.1}% cota k·eps/d_min {:.2} | estirado max de barra {} | F0+F1 {:.3}s F2 {:.3}s",
        cp.faces.len(),
        s.nodes,
        s.triangles,
        s.max_faces_at_point,
        s.max_stack,
        s.max_k,
        s.max_vertex_k,
        s.steiner,
        s.pinch_points,
        s.vertex_points_added,
        s.empty_cells,
        vertex_err,
        vertex_err / f.thickness,
        f64::from(s.max_faces_at_point) * f.thickness,
        s.max_vertex_offset,
        sl.last().copied().unwrap_or(0.0),
        percentile(&sl, 0.5),
        percentile(&sl, 0.9),
        percentile(&sl, 0.99),
        over1 * 100.0,
        f64::from(s.max_k) * f.thickness / d_min,
        figure_bar_strain(cp, f).map_or("n/d".to_string(), |x| format!("{:.3e} ({:.4}%)", x, x * 100.0)),
        o.f012_secs,
        o.f2_secs
    )
}

/// Exige la figura correcta: capas en orden, sin autointersección, un nodo por vértice y el
/// error de vértice dentro de ply·grosor.
fn assert_correct_figure(name: &str, cp: &CreasePattern, o: &Outcome) {
    let f = &o.fig;
    assert_eq!(strata_violations(f, &o.state), 0, "{name}: orden de capas violado");
    assert_eq!(certify_figure(f, &o.state), Ok(()), "{name}: la figura no se certifica");
    let (mesh, pos) = mesh_of(f);
    assert!(!self_intersects(&mesh, &pos), "{name}: la figura se autointersecta");
    for v in 0..cp.vertices.len() {
        let z = f.vertex_z(v).unwrap_or_else(|| panic!("{name}: vertice {v} sin altura"));
        assert!(
            z <= f64::from(f.stats.max_faces_at_point) * f.thickness,
            "{name}: error de vertice {z} > ply·grosor"
        );
    }
    assert!(f.stats.max_vertex_offset <= f.stats.overlay_eps, "{name}: (x, y) del vertice");
}

#[test]
fn los_patrones_generados_dan_figura_sin_atravesarse() {
    let cases: Vec<(&str, CreasePattern)> = vec![
        ("acordeon", cp_of(generators::accordion(4, 2, 3, 1.0), "acordeon")),
        ("miura 4x4", cp_of(generators::miura(4, 4, 0.9, 0.6, 0.5), "miura 4x4")),
        ("tree_star 5", cp_of(generators::tree_star(5, 1.0), "tree_star 5")),
        ("waterbomb 3", cp_of(generators::waterbomb(3, 1.0), "waterbomb 3")),
        ("waterbomb 5", cp_of(generators::waterbomb(5, 1.0), "waterbomb 5")),
    ];
    for (name, cp) in &cases {
        let o = figure_of(cp).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_correct_figure(name, cp, &o);
        eprintln!("{}", report(name, &o, cp));
    }
}

#[test]
fn sin_steiner_las_capas_del_waterbomb_quedan_coplanares_y_con_steiner_no() {
    for n in [3usize, 5] {
        let cp = cp_of(generators::waterbomb(n, 1.0), "waterbomb");
        let Ok(FlatLayers::Solved(s)) = solve_flat_layers(&cp, &LayerParams::default()) else {
            panic!("waterbomb {n} debia resolverse")
        };
        let thickness = paper_thickness(&cp);
        let plain = build_flat_figure_with(
            s.input(),
            s.graph(),
            &s.state,
            FigureOptions { thickness, steiner: false },
        )
        .expect("figura sin Steiner");
        assert!(strata_violations(&plain, &s.state) > 0, "waterbomb {n}: sin Steiner debia fallar");
        let full = build_flat_figure(s.input(), s.graph(), &s.state, thickness).expect("figura");
        assert!(full.stats.steiner > 0);
        assert_eq!(strata_violations(&full, &s.state), 0);
        let (mesh, pos) = mesh_of(&full);
        assert!(!self_intersects(&mesh, &pos));
    }
}

#[test]
fn la_deformacion_de_barra_de_la_figura_es_la_del_modelo_de_la_fisica() {
    use engine::physics::{PhysicsParams, PhysicsState};
    for n in [3usize, 5] {
        let cp = cp_of(generators::waterbomb(n, 1.0), "waterbomb");
        let o = figure_of(&cp).expect("figura");
        let strain = figure_bar_strain(&cp, &o.fig).expect("deformacion");
        // Cuenta independiente: cada barra del modelo de la fisica frente a su reposo.
        let state =
            PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).expect("fisica");
        let pos = o.fig.positions_3d();
        let mut expected = 0.0f64;
        for b in &state.bars {
            let (a, c) = (o.fig.vertex_node(b.i), o.fig.vertex_node(b.j));
            let (a, c) = (a.expect("nodo"), c.expect("nodo"));
            let d = pos[c as usize] - pos[a as usize];
            let len = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt();
            expected = expected.max((len - b.rest_length).abs() / b.rest_length);
        }
        assert_eq!(strain.to_bits(), expected.to_bits(), "waterbomb {n}");
        // Las capas separadas estiran las barras un poco, pero muy por debajo del umbral de
        // aviso de la fisica (2 %): el grosor es 1e-3 de la barra media.
        assert!(strain > 0.0, "waterbomb {n}: sin capas apiladas no hay estirado");
        assert!(strain < engine::physics::DISTORTION_WARNING, "waterbomb {n}: {strain}");
    }
}

#[test]
fn el_miura_mal_asignado_no_da_figura() {
    // beta = 1.2 es Unsatisfiable en F1: nunca se inventa una figura.
    let cp =
        miura_mal_asignado(cp_of(generators::miura(4, 4, 1.2, 0.8, 1.0), "miura beta 1.2"), 1.0);
    assert!(figure_of(&cp).is_err());
}

// ------------------------------------------------------------------ corpus local

#[test]
#[ignore = "corpus local: lee los FOLD exportados de ORIGAMI_FOLD_DIR"]
fn flat_figure_corpus() {
    let dir = std::env::var_os("ORIGAMI_FOLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0"));
    let mut seen = 0;
    for name in ["bookman", "genericman16", "hutao", "dragon_drop_cp"] {
        let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.fold"))) else {
            eprintln!("SALTADO: no existe {name}.fold en {}", dir.display());
            continue;
        };
        let cp = formats::fold::from_fold(&text).unwrap_or_else(|e| panic!("{name}: {e:?}")).cp;
        seen += 1;
        match figure_of(&cp) {
            Ok(o) => {
                eprintln!("{}", report(name, &o, &cp));
                if name == "bookman" || name == "genericman16" {
                    assert_correct_figure(name, &cp, &o);
                }
            }
            Err(e) => {
                eprintln!("{name}: sin figura ({e})");
                assert!(name == "hutao" || name == "dragon_drop_cp", "{name} debia dar figura");
            }
        }
    }
    if seen == 0 {
        eprintln!("SALTADO: ORIGAMI_FOLD_DIR no tiene los FOLD del corpus");
    }
}

#[test]
#[ignore = "necesita FF_EXAMPLES_DIR (la carpeta examples de Flat-Folder); FIG_MAX_FACES acota el tamano"]
fn flat_figure_ff_sweep() {
    let Some(root) = std::env::var_os("FF_EXAMPLES_DIR").map(PathBuf::from).filter(|p| p.is_dir())
    else {
        eprintln!("SALTADO: FF_EXAMPLES_DIR no apunta a una carpeta");
        return;
    };
    let max_faces: usize =
        std::env::var("FIG_MAX_FACES").ok().and_then(|v| v.parse().ok()).unwrap_or(120);
    let sets = std::env::var("FIG_SETS").unwrap_or_else(|_| "instagram".to_string());
    let verbose = std::env::var("FIG_VERBOSE").is_ok();
    let mut tally: BTreeMap<String, usize> = BTreeMap::new();
    let mut steiner_examples: Vec<(usize, String)> = Vec::new();
    let mut interior_examples: Vec<String> = Vec::new();
    let mut total_f2 = 0.0;
    let mut worst = (0.0f64, String::new());
    let mut slope_max: Vec<f64> = Vec::new();
    let mut strain_max: Vec<f64> = Vec::new();
    let mut worst_strain = (0.0f64, String::new(), 0usize);
    let mut over_warning = 0usize;
    let mut pinch_designs = 0usize;
    for set in sets.split(',') {
        let mut files: Vec<PathBuf> = std::fs::read_dir(root.join(set))
            .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect())
            .unwrap_or_default();
        files.sort();
        for path in files {
            let name =
                path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if !name.ends_with(".fold") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let Ok(imported) = formats::fold::from_fold(&text) else {
                *tally.entry("import fallido".into()).or_default() += 1;
                continue;
            };
            let cp = imported.cp;
            if cp.faces.is_empty() || cp.faces.len() > max_faces {
                continue;
            }
            let key = format!("{set}/{name}");
            match figure_of(&cp) {
                Ok(o) => {
                    let bad = strata_violations(&o.fig, &o.state);
                    let (mesh, pos) = mesh_of(&o.fig);
                    let hits = self_intersects(&mesh, &pos);
                    let cyclic = o.state.has_global_cycle(cp.faces.len());
                    let class = format!(
                        "figura{}{}{}",
                        if bad > 0 { " ESTRATOS-MALOS" } else { "" },
                        if hits { " AUTOINTERSECTA" } else { "" },
                        if cyclic { " (ciclico)" } else { "" }
                    );
                    *tally.entry(class).or_default() += 1;
                    if o.fig.stats.steiner > 0 {
                        *tally.entry("con Steiner".into()).or_default() += 1;
                        steiner_examples.push((cp.faces.len(), key.clone()));
                    }
                    if o.fig.stats.pinch_points > 0 {
                        pinch_designs += 1;
                    }
                    if o.fig.stats.vertex_points_added > 0 {
                        *tally.entry("con vertices rectos insertados".into()).or_default() += 1;
                    }
                    if o.fig.notes.iter().any(|n| matches!(n, ZNote::InteriorContact { .. })) {
                        interior_examples.push(key.clone());
                    }
                    total_f2 += o.f2_secs;
                    if o.f2_secs > worst.0 {
                        worst = (o.f2_secs, key.clone());
                    }
                    let (sl, _) = slopes(&o.fig);
                    slope_max.push(sl.last().copied().unwrap_or(0.0));
                    let strain = figure_bar_strain(&cp, &o.fig).unwrap_or(0.0);
                    strain_max.push(strain);
                    if strain > worst_strain.0 {
                        worst_strain = (strain, key.clone(), cp.faces.len());
                    }
                    if strain > engine::physics::DISTORTION_WARNING {
                        over_warning += 1;
                    }
                    if verbose || bad > 0 || hits {
                        eprintln!("{}", report(&key, &o, &cp));
                    }
                }
                Err(e) => {
                    let class: String = e.chars().take(40).collect();
                    *tally.entry(format!("sin figura: {class}")).or_default() += 1;
                    if verbose {
                        eprintln!("{key}: {e}");
                    }
                }
            }
        }
    }
    steiner_examples.sort();
    slope_max.sort_by(|a, b| a.total_cmp(b));
    strain_max.sort_by(|a, b| a.total_cmp(b));
    eprintln!("RESUMEN ({sets}, <= {max_faces} caras): {tally:#?}");
    eprintln!("disenos con pellizco (SCC): {pinch_designs}");
    eprintln!("InteriorContact: {interior_examples:?}");
    eprintln!(
        "Steiner, los 5 mas pequenos: {:?}",
        &steiner_examples[..steiner_examples.len().min(5)]
    );
    eprintln!(
        "F2 total {total_f2:.2}s, peor {:.3}s en {}; pendiente max por diseno: mediana {:.2} p90 {:.2} max {:.2}",
        worst.0,
        worst.1,
        percentile(&slope_max, 0.5),
        percentile(&slope_max, 0.9),
        slope_max.last().copied().unwrap_or(0.0)
    );
    eprintln!(
        "estirado max de barra por diseno ({} figuras): mediana {:.3e} p90 {:.3e} max {:.3e}",
        strain_max.len(),
        percentile(&strain_max, 0.5),
        percentile(&strain_max, 0.9),
        strain_max.last().copied().unwrap_or(0.0)
    );
    eprintln!(
        "estirado: {over_warning} figuras por encima del 2 % de aviso de la fisica; el peor, {:.3e} en {} ({} caras)",
        worst_strain.0, worst_strain.1, worst_strain.2
    );
}
