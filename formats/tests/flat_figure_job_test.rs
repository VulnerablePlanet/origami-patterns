//! Fachada reanudable `FinalFigureJob` (cambio `estado-plano-con-capas`, tarea 2B.5): F0 → F1 →
//! F2 en una sola máquina de estados con presupuesto de trabajo por paso (para F3: presupuesto
//! por frame).
//!
//! Se prueba sobre los patrones GENERADOS (waterbomb, Miura, tree_star, acordeón):
//!
//! * `step(1) == step(inf)` bit a bit (y con otros troceados), progreso monótono, fases en
//!   orden;
//! * el resultado es EXACTAMENTE el de llamar a F1 + F2 + certificación a mano;
//! * cada fallo tiene su variante: `NotFlat`, `Unsatisfiable`, `TooHard`, y nunca hay `Figure`
//!   sin certificar (los tipos lo impiden: la fase Figure solo recibe un `Solved`).

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::flat_figure::{
    build_flat_figure, certify_figure, paper_thickness, FinalFigureFailure, FinalFigureJob,
    FinalFigureOutcome, FinalFigureParams, FinalPhase, FinalStatus,
};
use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams, LayerPhase};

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

fn patterns() -> Vec<(&'static str, CreasePattern)> {
    vec![
        ("acordeon", cp_of(generators::accordion(4, 2, 3, 1.0), "acordeon")),
        ("miura 4x4", cp_of(generators::miura(4, 4, 0.9, 0.6, 0.5), "miura")),
        ("tree_star 5", cp_of(generators::tree_star(5, 1.0), "tree_star")),
        ("waterbomb 3", cp_of(generators::waterbomb(3, 1.0), "waterbomb 3")),
        ("waterbomb 5", cp_of(generators::waterbomb(5, 1.0), "waterbomb 5")),
    ]
}

/// Corre el job con `chunk` unidades por paso; devuelve el resultado, las fases vistas en orden
/// y si las unidades fueron monótonas.
fn run(
    cp: &CreasePattern,
    params: FinalFigureParams,
    chunk: u64,
) -> (FinalFigureOutcome, Vec<FinalPhase>, bool) {
    let mut job = FinalFigureJob::new(cp, params);
    let mut phases: Vec<FinalPhase> = Vec::new();
    let mut last_units = 0u64;
    let mut monotone = true;
    while let FinalStatus::Running { phase, units_done } = job.step(chunk) {
        if phases.last() != Some(&phase) {
            phases.push(phase);
        }
        monotone &= units_done >= last_units;
        last_units = units_done;
    }
    (job.into_outcome().expect("al terminar hay resultado"), phases, monotone)
}

#[test]
fn el_troceado_no_cambia_el_resultado_bit_a_bit() {
    for (name, cp) in patterns() {
        let params = FinalFigureParams::default();
        let (whole, ..) = run(&cp, params, u64::MAX);
        for chunk in [1u64, 7, 64] {
            let (sliced, _, monotone) = run(&cp, params, chunk);
            assert_eq!(format!("{whole:?}"), format!("{sliced:?}"), "{name}: troceo {chunk}");
            assert!(monotone, "{name}: las unidades no son monotonas con troceo {chunk}");
        }
        assert!(matches!(whole, FinalFigureOutcome::Figure(_)), "{name}: debia dar figura");
    }
}

#[test]
fn las_fases_van_en_orden_y_acaban_en_la_verificacion() {
    let cp = cp_of(generators::waterbomb(5, 1.0), "waterbomb 5");
    let (_, phases, _) = run(&cp, FinalFigureParams::default(), 1);
    assert!(phases.windows(2).all(|w| w[0] < w[1]), "fases desordenadas: {phases:?}");
    assert_eq!(phases.first(), Some(&FinalPhase::Layers(LayerPhase::Overlay)));
    // Cerrar la busqueda no cuesta unidades: el paso que la termina sigue con la figura, asi que
    // `Figure` puede no verse como pausa; la certificacion si, siempre la ultima.
    assert_eq!(phases.last(), Some(&FinalPhase::Verify));
    assert!(phases.iter().any(|p| matches!(p, FinalPhase::Layers(LayerPhase::Search))));
}

#[test]
fn el_job_da_exactamente_lo_que_dan_f1_f2_y_la_certificacion_a_mano() {
    for (name, cp) in patterns() {
        let FlatLayers::Solved(s) = solve_flat_layers(&cp, &LayerParams::default()).expect("capas")
        else {
            panic!("{name}: debia resolverse")
        };
        let by_hand =
            build_flat_figure(s.input(), s.graph(), &s.state, paper_thickness(&cp)).expect("fig");
        assert_eq!(certify_figure(&by_hand, &s.state), Ok(()), "{name}");
        let (out, ..) = run(&cp, FinalFigureParams::default(), u64::MAX);
        let FinalFigureOutcome::Figure(f) = out else { panic!("{name}: sin figura") };
        assert_eq!(f.figure, by_hand, "{name}");
        assert_eq!(f.state, s.state, "{name}");
        assert_eq!(f.layers, s.stats, "{name}");
    }
}

#[test]
fn un_grosor_explicito_manda_y_uno_invalido_es_error_tipado_sin_calcular_capas() {
    let cp = cp_of(generators::waterbomb(3, 1.0), "waterbomb 3");
    let (out, ..) =
        run(&cp, FinalFigureParams { thickness: Some(0.25), ..FinalFigureParams::default() }, 8);
    let FinalFigureOutcome::Figure(f) = out else { panic!("sin figura") };
    assert_eq!(f.figure.thickness, 0.25);
    for bad in [0.0, -1.0, f64::NAN] {
        let params = FinalFigureParams { thickness: Some(bad), ..FinalFigureParams::default() };
        let mut job = FinalFigureJob::new(&cp, params);
        // Falla ANTES de gastar trabajo en las capas: un solo paso termina.
        assert_eq!(job.step(1), FinalStatus::Done);
        assert!(matches!(
            job.into_outcome(),
            Some(FinalFigureOutcome::Failed(FinalFigureFailure::Figure(_)))
        ));
    }
}

#[test]
fn cada_fallo_tiene_su_variante_y_nunca_hay_figura() {
    // Unsatisfiable: el Miura mal asignado.
    let bad =
        miura_mal_asignado(cp_of(generators::miura(4, 4, 1.2, 0.8, 1.0), "miura beta 1.2"), 1.0);
    let (out, ..) = run(&bad, FinalFigureParams::default(), 5);
    assert!(matches!(out, FinalFigureOutcome::Unsatisfiable(_)), "{out:?}");
    // NotFlat: un vértice interior movido.
    let mut moved = cp_of(generators::waterbomb(3, 1.0), "waterbomb 3");
    let v = (0..moved.vertices.len()).find(|&v| !moved.vertices[v].is_boundary).expect("interior");
    moved.vertices[v].position.x += 0.013;
    let (out, ..) = run(&moved, FinalFigureParams::default(), 5);
    assert!(matches!(out, FinalFigureOutcome::NotFlat(_)), "{out:?}");
    // TooHard: tope de trabajo 0 en un patrón con componente libre (waterbomb 5).
    let wb = cp_of(generators::waterbomb(5, 1.0), "waterbomb 5");
    let capped = FinalFigureParams {
        layers: LayerParams { work_cap: Some(0), ..LayerParams::default() },
        ..FinalFigureParams::default()
    };
    let (a, ..) = run(&wb, capped, u64::MAX);
    let (b, ..) = run(&wb, capped, 1);
    assert!(matches!(a, FinalFigureOutcome::TooHard { .. }), "{a:?}");
    assert_eq!(format!("{a:?}"), format!("{b:?}"), "TooHard no reproducible");
}

#[test]
fn un_job_terminado_sigue_terminado_y_un_paso_mas_no_cambia_nada() {
    let cp = cp_of(generators::waterbomb(3, 1.0), "waterbomb 3");
    let mut job = FinalFigureJob::new(&cp, FinalFigureParams::default());
    while job.step(u64::MAX) != FinalStatus::Done {}
    let units = job.units_done();
    let before = format!("{:?}", job.outcome());
    assert_eq!(job.step(10), FinalStatus::Done);
    assert_eq!(job.units_done(), units);
    assert_eq!(before, format!("{:?}", job.outcome()));
    assert_eq!(job.phase(), None);
}

// ------------------------------------------------------------------ 2B.4 cíclicos (corpus FF)

/// Los seis diseños cíclicos de Flat-Folder (los mismos del oráculo de F1) y los cíclicos del
/// barrido: el job da figura certificada (0 intersecciones, estratos en orden) y el estado es
/// cíclico de verdad. Si un cíclico penetrara saldría `Pinch`/`ZInfeasible`, nunca una malla.
#[test]
#[ignore = "necesita FF_EXAMPLES_DIR (la carpeta examples de Flat-Folder); FIG_MAX_FACES acota el tamano"]
fn flat_figure_cyclic_corpus() {
    let Some(root) =
        std::env::var_os("FF_EXAMPLES_DIR").map(std::path::PathBuf::from).filter(|p| p.is_dir())
    else {
        eprintln!("SALTADO: FF_EXAMPLES_DIR no apunta a una carpeta");
        return;
    };
    let named = [
        "instagram/006_ku_Thirds_Pinwheel.fold",
        "instagram/102_traditionaloripa_Pinwheel.fold",
        "instagram/007_ku_Pinwheel_Pockets.fold",
        "grids/002_brown_2x2_D1.fold",
        "grids/026_brown_4x4_A4.fold",
        "grids/320_brown_4x4_D60.fold",
    ];
    let mut cyclic = 0usize;
    for name in named {
        let Ok(text) = std::fs::read_to_string(root.join(name)) else {
            eprintln!("  saltado (no existe): {name}");
            continue;
        };
        let cp = formats::fold::from_fold(&text).unwrap_or_else(|e| panic!("{name}: {e:?}")).cp;
        let (out, ..) = run(&cp, FinalFigureParams::default(), 4096);
        match out {
            FinalFigureOutcome::Figure(f) => {
                let is_cyclic = f.state.has_global_cycle(cp.faces.len());
                eprintln!(
                    "{name}: {} caras, ciclico {is_cyclic}, nodos {}, k max {}, steiner {}",
                    cp.faces.len(),
                    f.figure.nodes.len(),
                    f.figure.stats.max_k,
                    f.figure.stats.steiner
                );
                cyclic += usize::from(is_cyclic);
            }
            other => panic!("{name}: un ciclico debia dar figura certificada: {other:?}"),
        }
    }
    eprintln!("{cyclic} figuras de estado ciclico certificadas");
    assert!(
        cyclic >= 3 || cyclic == 0,
        "se esperaban >= 3 estados ciclicos (o ninguno si falta el corpus)"
    );
}

// ------------------------------------------------------- F3-W1 (W.1): lo que el worker necesita

#[test]
fn la_figura_lleva_el_volteo_de_cada_cara_del_patron_convexificado() {
    // El cliente pinta anverso y reverso por `face_flipped`; los indices de cara de la figura
    // son los del CP CONVEXIFICADO (trampa #2387), asi que el volteo ha de ser el de ESE patron.
    use engine::flat_diagnosis::{convexify, flat_frame};
    let cp = cp_of(generators::waterbomb(3, 1.0), "waterbomb 3");
    let tol = LayerParams::default().rel_tolerance;
    let convex = convexify(&cp, tol).expect("waterbomb 3 convexifica");
    let esperado = flat_frame(&convex, tol).expect("frame").face_flipped;
    let (outcome, ..) = run(&cp, FinalFigureParams::default(), u64::MAX);
    let FinalFigureOutcome::Figure(fig) = outcome else { panic!("debia dar figura") };
    assert_eq!(fig.face_flipped, esperado);
    assert!(esperado.iter().any(|&b| b) && esperado.iter().any(|&b| !b), "debe haber de ambos");
    // Todo triangulo apunta a una cara con volteo conocido.
    assert!(fig.figure.triangles.iter().all(|t| (t.face as usize) < fig.face_flipped.len()));
}

#[test]
fn convex_input_esta_desde_el_arranque_y_es_el_patron_convexificado() {
    use engine::flat_diagnosis::convexify;
    let cp = cp_of(generators::waterbomb(3, 1.0), "waterbomb 3");
    let mut job = FinalFigureJob::new(&cp, FinalFigureParams::default());
    let tol = LayerParams::default().rel_tolerance;
    let convex = convexify(&cp, tol).unwrap();
    {
        let got = job.convex_input().expect("desde la fase Layers");
        assert_eq!(got.vertices.len(), convex.vertices.len());
        assert_eq!(got.faces.len(), convex.faces.len());
        assert_eq!(got.creases.len(), convex.creases.len());
    }
    while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
    assert!(job.convex_input().is_some(), "tambien al terminar");
}
