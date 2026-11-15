//! Hitos de plegado (`engine::flat_milestones`): la cadena de estados planos certificados que
//! va del papel a la figura, sobre patrones reales del repo.
//!
//! Los números de la grulla son MEDIDOS (spike `plegado-por-etapas`): ocho operaciones y el
//! colapso final de la base pájaro (39 pliegues) en ~0,1 s.

use editor_core::generators;
use engine::cp::CreasePattern;
use engine::flat_figure::{
    figure_self_intersects, FinalFigure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams,
    FinalStatus,
};
use engine::flat_milestones::{
    ChainEnd, MilestoneChain, MilestoneJob, MilestoneParams, MilestoneStep, OperationKind,
    StopReason,
};

fn miura_4x4() -> CreasePattern {
    generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap()
}

fn waterbomb(n: usize) -> CreasePattern {
    generators::waterbomb(n, 1.0).unwrap().to_crease_pattern().unwrap()
}

fn crane() -> CreasePattern {
    let text =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crane.fold"))
            .unwrap();
    formats::fold::from_fold(&text).unwrap().cp
}

fn figure_of(cp: &CreasePattern) -> (CreasePattern, FinalFigure) {
    let mut job = FinalFigureJob::new(cp, FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
    let convex = job.convex_input().expect("convexificable").clone();
    match job.into_outcome().unwrap() {
        FinalFigureOutcome::Figure(f) => (convex, *f),
        other => {
            panic!("sin figura: {:?}", format!("{other:?}").chars().take(200).collect::<String>())
        }
    }
}

fn chain_of(
    cp: &CreasePattern,
    fig: &FinalFigure,
    chunk: u64,
    params: MilestoneParams,
) -> MilestoneChain {
    let mut job = MilestoneJob::new(cp, fig, params).expect("desarrollo plano");
    while let MilestoneStep::Running { .. } = job.step(chunk) {}
    job.into_outcome().unwrap()
}

/// Lo que toda cadena promete.
fn assert_chain(name: &str, cp: &CreasePattern, fig: &FinalFigure, chain: &MilestoneChain) {
    let n = chain.milestones.len();
    assert!(n >= 2, "{name}: {n} hitos");
    // el último hito es la figura (misma asignación, misma figura)
    let last = chain.milestones.last().unwrap();
    let asg: Vec<_> = cp.creases.iter().map(|c| c.assignment).collect();
    assert_eq!(last.assignment, asg, "{name}");
    assert_eq!(last.figure, fig.figure, "{name}");
    assert!(last.op.is_none(), "{name}");
    // el primero es el papel (o, si no se llegó, lo más desplegado)
    let first = &chain.milestones[0];
    if matches!(chain.end, ChainEnd::Paper | ChainEnd::Collapse { .. }) {
        assert!(first.folded().is_empty(), "{name}: el primer hito no es el papel");
    }
    // cada hito: certificado (0 pares Möller), con menos pliegues que el siguiente, y con la
    // operación que lo lleva al siguiente
    for k in 0..n {
        let h = &chain.milestones[k];
        assert!(!figure_self_intersects(&h.figure), "{name}: el hito {k} se atraviesa");
        if k + 1 < n {
            let next = &chain.milestones[k + 1];
            assert!(h.folded().len() < next.folded().len(), "{name}: hito {k}");
            let op = h.op.as_ref().unwrap_or_else(|| panic!("{name}: el hito {k} no tiene op"));
            assert!(op.creases.contains(&op.crease), "{name}");
            // la operación solo toca pliegues que están plegados en el hito más plegado y no
            // en el menos plegado
            for &c in &op.creases {
                assert!(next.assignment[c].is_fold(), "{name}: hito {k}, pliegue {c}");
                assert!(!h.assignment[c].is_fold(), "{name}: hito {k}, pliegue {c}");
            }
            match op.kind {
                OperationKind::Collapse => {
                    assert_eq!(k, 0, "{name}: el colapso es la primera operacion");
                    assert!(op.faces.is_empty());
                }
                OperationKind::Simple => assert!(op.flipped.is_empty() && !op.faces.is_empty()),
                OperationKind::Inverted => assert!(!op.flipped.is_empty()),
            }
        }
    }
}

#[test]
fn la_miura_se_descompone_hasta_el_papel() {
    let (cp, fig) = figure_of(&miura_4x4());
    let chain = chain_of(&cp, &fig, u64::MAX, MilestoneParams::default());
    assert_chain("miura", &cp, &fig, &chain);
    assert_eq!(chain.end, ChainEnd::Paper, "{:?}", chain.end);
}

/// MEDIDO en 9 numeraciones de cada patrón. Con los empates por índice, el waterbomb 3 llegaba al
/// papel en 7 y acababa en un colapso de 8 pliegues en 2, y el waterbomb 5 acababa en un colapso
/// de 106 pliegues en las 9. Con los empates por GEOMETRÍA el resultado ya no depende de la
/// numeración: el waterbomb 3 acaba en el colapso de 8 pliegues en las 9 y el waterbomb 5 llega
/// al papel en las 9.
#[test]
fn el_waterbomb_3_se_descompone_hasta_un_colapso_de_ocho_pliegues() {
    let (cp, fig) = figure_of(&waterbomb(3));
    let chain = chain_of(&cp, &fig, u64::MAX, MilestoneParams::default());
    assert_chain("waterbomb_3", &cp, &fig, &chain);
    match &chain.end {
        ChainEnd::Collapse { folded } => assert_eq!(folded.len(), 8, "{folded:?}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn el_waterbomb_5_se_descompone_hasta_el_papel() {
    let (cp, fig) = figure_of(&waterbomb(5));
    let chain = chain_of(&cp, &fig, u64::MAX, MilestoneParams::default());
    assert_chain("waterbomb_5", &cp, &fig, &chain);
    assert_eq!(chain.end, ChainEnd::Paper, "{:?}", chain.end);
}

/// MEDIDO: 10 hitos (papel, colapso de 39 pliegues = la base pájaro, siete operaciones más y la
/// figura de 102) en ~0,1 s.
#[test]
fn la_grulla_da_ocho_operaciones_y_el_colapso_de_la_base_pajaro() {
    let (cp, fig) = figure_of(&crane());
    let t0 = std::time::Instant::now();
    let chain = chain_of(&cp, &fig, u64::MAX, MilestoneParams::default());
    let secs = t0.elapsed().as_secs_f64();
    assert_chain("grulla", &cp, &fig, &chain);
    let counts: Vec<usize> = chain.milestones.iter().map(|h| h.folded().len()).collect();
    // la cadena automatica elige el grupo MENOR primero: otro orden que la cadena a mano del
    // spike (95/57/47...), con el mismo colapso de 39 pliegues
    assert_eq!(counts, vec![0, 39, 45, 53, 61, 69, 79, 87, 94, 102], "{counts:?}");
    assert_eq!(chain.end, ChainEnd::Collapse { folded: chain.milestones[1].folded() });
    let kinds: Vec<OperationKind> = (0..9).map(|k| chain.operation(k).unwrap().kind).collect();
    assert_eq!(kinds[0], OperationKind::Collapse);
    assert!(kinds[1..].contains(&OperationKind::Simple));
    assert!(kinds[1..].contains(&OperationKind::Inverted));
    assert!(secs < 10.0, "la cadena tardo {secs} s (medido ~0,1 s optimizado)");
}

/// Pares de caras QUIETAS (fuera del grupo que se mueve) que cambian de orden FISICO entre cada
/// hito y el siguiente. El marco plano de cada hito ancla una cara: si es del grupo, lo quieto
/// sale reflejado (girado π) en ese marco y «encima» y «debajo» se intercambian.
fn quiet_order_changes(chain: &MilestoneChain) -> Vec<(usize, usize)> {
    use engine::flat_layers::math::unpair_key;
    let mut out = Vec::new();
    for k in 0..chain.milestones.len() - 1 {
        let (lo, hi) = (&chain.milestones[k], &chain.milestones[k + 1]);
        let op = lo.op.as_ref().unwrap();
        if op.kind == OperationKind::Collapse {
            continue;
        }
        let mut changed = 0;
        for (key, &hi_above) in &hi.state.order {
            let (a, b) = unpair_key(*key);
            let (a, b) = (a as usize, b as usize);
            if op.faces.contains(&a) || op.faces.contains(&b) {
                continue;
            }
            let Some(&lo_above) = lo.state.order.get(key) else { continue };
            let flip = lo.state.maps[a].det() * hi.state.maps[a].det() < 0.0;
            if lo_above != (hi_above != flip) {
                changed += 1;
            }
        }
        out.push((k, changed));
    }
    out
}

/// GARANTIZA: lo que no se mueve entre dos hitos conserva su orden de capas FISICO (no se mueve:
/// es el mismo papel). MEDIDO en el spike `traspaso-por-etapas`: en un estrechado de la grulla el
/// orden esperado se imponia en el marco del hito vecino sin voltearlo, y la interpolacion entre
/// los dos hitos ya cruzaba capas que no se mueven.
#[test]
fn lo_quieto_conserva_su_orden_fisico_entre_hitos() {
    for (name, cp) in [("grulla", crane()), ("waterbomb_3", waterbomb(3)), ("miura", miura_4x4())] {
        let (cp, fig) = figure_of(&cp);
        let chain = chain_of(&cp, &fig, u64::MAX, MilestoneParams::default());
        let changes = quiet_order_changes(&chain);
        assert!(changes.iter().all(|&(_, c)| c == 0), "{name}: {changes:?}");
    }
}

#[test]
fn la_cadena_es_determinista_y_no_depende_del_troceo() {
    let (cp, fig) = figure_of(&waterbomb(3));
    let a = chain_of(&cp, &fig, 1, MilestoneParams::default());
    let b = chain_of(&cp, &fig, 64, MilestoneParams::default());
    let c = chain_of(&cp, &fig, u64::MAX, MilestoneParams::default());
    let key = |ch: &MilestoneChain| -> Vec<_> {
        ch.milestones
            .iter()
            .map(|h| (h.assignment.clone(), h.op.clone(), h.state.order.clone()))
            .collect()
    };
    assert_eq!(key(&a), key(&b));
    assert_eq!(key(&b), key(&c));
    assert_eq!(a.end, c.end);
    assert_eq!(a.units, c.units);
}

#[test]
fn un_tope_de_trabajo_corta_la_cadena_diciendo_donde_se_quedo() {
    let (cp, fig) = figure_of(&crane());
    let params = MilestoneParams { work_cap: 60, ..MilestoneParams::default() };
    let chain = chain_of(&cp, &fig, 16, params);
    let ChainEnd::Stopped { folded, reason } = &chain.end else { panic!("{:?}", chain.end) };
    assert_eq!(*reason, StopReason::Budget);
    // el primer hito es el mas desplegado que se alcanzo y `folded` son sus pliegues
    assert_eq!(*folded, chain.milestones[0].folded());
    assert!(!folded.is_empty());
    assert!(
        chain.milestones.len() >= 2 && chain.units <= 60 + engine::flat_milestones::REALIZE_UNITS
    );
    assert_eq!(chain.milestones.last().unwrap().folded().len(), 102);
}

#[test]
fn cancelar_es_soltar_el_job_y_cada_paso_es_acotado() {
    let (cp, fig) = figure_of(&crane());
    let mut job = MilestoneJob::new(&cp, &fig, MilestoneParams::default()).unwrap();
    let mut last = 0;
    for _ in 0..5 {
        match job.step(1) {
            MilestoneStep::Running { units_done, .. } => {
                assert!(units_done > last);
                assert!(units_done - last <= engine::flat_milestones::REALIZE_UNITS);
                last = units_done;
            }
            MilestoneStep::Done => panic!("termino demasiado pronto"),
        }
    }
    assert!(job.outcome().is_none());
}

#[test]
#[ignore = "diagnostico"]
fn diag_cadenas() {
    for (name, cp) in [("miura", miura_4x4()), ("wb3", waterbomb(3))] {
        let (cp, fig) = figure_of(&cp);
        let chain = chain_of(&cp, &fig, u64::MAX, MilestoneParams::default());
        println!("== {name}: {:?} units {} realiz {}", chain.end, chain.units, chain.realizations);
        for (k, h) in chain.milestones.iter().enumerate() {
            let op =
                h.op.as_ref()
                    .map(|o| (o.kind, o.creases.clone(), o.faces.clone(), o.flipped.clone()));
            println!("  hito {k}: {} plegados; op a k+1 = {op:?}", h.folded().len());
        }
    }
}
