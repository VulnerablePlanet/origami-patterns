//! Calculo de montes y valles por el protocolo: la peticion `AssignRequest`, `run_assign` (el
//! mismo bucle en el worker y en nativo, sobre la numeracion CANONICA) y su paso por
//! `serve_request`.

use editor_core::generators;
use engine::cp::{CreaseAssignment, CreasePattern};
use figure_protocol::{
    decode, encode, run_assign, run_job, serve_request, AssignReport, AssignRequest, AssignVerdict,
    AssignedMv, CulpritCause, CulpritGeom, FigureRequest, FigureVerdict, WorkerMsg, PROTOCOL,
};
use CreaseAssignment::{Mountain, Valley};

fn doc_cp(
    doc: Result<editor_core::document::EditorDocument, generators::GeneratorError>,
) -> CreasePattern {
    doc.expect("generador").to_crease_pattern().expect("planariza")
}

pub fn crane() -> CreasePattern {
    let text =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crane.fold"))
            .unwrap();
    formats::fold::from_fold(&text).unwrap().cp
}

/// Los patrones generados del repo y la grulla.
pub fn corpus() -> Vec<(&'static str, CreasePattern)> {
    vec![
        ("miura_2x2", doc_cp(generators::miura(2, 2, 0.9, 0.6, 0.5))),
        ("miura_3x3", doc_cp(generators::miura(3, 3, 0.9, 0.6, 0.5))),
        ("miura_4x4", doc_cp(generators::miura(4, 4, 0.9, 0.6, 0.5))),
        ("waterbomb_3", doc_cp(generators::waterbomb(3, 1.0))),
        ("waterbomb_5", doc_cp(generators::waterbomb(5, 1.0))),
        ("acordeon_4", doc_cp(generators::accordion(4, 2, 4, 1.0))),
        ("tree_star_4", doc_cp(generators::tree_star(4, 1.0))),
        ("tree_star_5", doc_cp(generators::tree_star(5, 1.0))),
        ("grulla", crane()),
    ]
}

/// Todos los pliegues a monte: lo que queda cuando el archivo no trae la asignacion.
pub fn erased(cp: &CreasePattern) -> CreasePattern {
    let mut out = cp.clone();
    for c in out.creases.iter_mut().filter(|c| c.assignment.is_fold()) {
        c.assignment = Mountain;
    }
    out
}

pub fn all_free(cp: &CreasePattern) -> Vec<bool> {
    vec![true; cp.creases.len()]
}

pub fn assign(cp: &CreasePattern, free: Vec<bool>) -> AssignReport {
    run_assign(&AssignRequest::new(7, cp.clone(), free), |_, _| {}, || true).expect("sin cancelar")
}

fn assigned(r: AssignReport) -> AssignedMv {
    match r.verdict {
        AssignVerdict::Assigned(a) => *a,
        other => panic!("debia asignar: {other:?}"),
    }
}

pub fn applied(cp: &CreasePattern, a: &[CreaseAssignment]) -> CreasePattern {
    let mut out = cp.clone();
    for (c, &x) in out.creases.iter_mut().zip(a) {
        c.assignment = x;
    }
    out
}

pub fn figure_certified(cp: &CreasePattern) -> bool {
    let req = FigureRequest {
        protocol: PROTOCOL,
        job: 1,
        cp: cp.clone(),
        work_cap: None,
        thickness: None,
    };
    matches!(run_job(&req, |_, _| {}, || true).map(|r| r.verdict), Some(FigureVerdict::Figure(_)))
}

#[test]
fn cada_patron_del_repo_sin_asignacion_recibe_una_con_figura_certificada() {
    for (name, cp) in corpus() {
        if name == "waterbomb_5" || name == "grulla" {
            continue; // en el test lento
        }
        let input = erased(&cp);
        let a = assigned(assign(&input, all_free(&input)));
        assert_eq!(a.assignment.len(), cp.creases.len(), "{name}");
        assert!(figure_certified(&applied(&input, &a.assignment)), "{name}: sin figura");
        assert_eq!(a.pinned, 0);
        assert!(a.valleys >= a.mountains, "{name}: la convencion");
        assert!(a.distinct >= 2, "{name}: sin fijados, el volteo global es otra solucion");
    }
}

#[test]
#[ignore = "lento en debug: waterbomb 5 y grulla"]
fn el_waterbomb_5_y_la_grulla_sin_asignacion_reciben_una_con_figura_certificada() {
    for (name, cp) in corpus() {
        if name != "waterbomb_5" && name != "grulla" {
            continue;
        }
        let input = erased(&cp);
        let a = assigned(assign(&input, all_free(&input)));
        assert!(figure_certified(&applied(&input, &a.assignment)), "{name}: sin figura");
    }
}

#[test]
fn los_fijados_conservan_su_valor_y_los_libres_se_recalculan() {
    let cp = doc_cp(generators::miura(4, 4, 0.9, 0.6, 0.5));
    let folds: Vec<usize> =
        (0..cp.creases.len()).filter(|&i| cp.creases[i].assignment.is_fold()).collect();
    let mut free = vec![false; cp.creases.len()];
    let mut input = cp.clone();
    for &i in folds.iter().step_by(3) {
        free[i] = true;
        input.creases[i].assignment = Mountain;
    }
    let a = assigned(assign(&input, free.clone()));
    assert_eq!(a.free as usize, folds.iter().step_by(3).count());
    for &i in &folds {
        if !free[i] {
            assert_eq!(a.assignment[i], cp.creases[i].assignment, "fijado {i}");
        }
    }
    assert!(figure_certified(&applied(&input, &a.assignment)));
}

#[test]
fn unos_fijados_incompatibles_se_localizan_en_el_vertice() {
    // Un vertice interior con sus cuatro pliegues fijados a monte: ninguna asignacion de los
    // demas lo arregla.
    let cp = doc_cp(generators::miura(3, 3, 0.9, 0.6, 0.5));
    let v = interior_degree_4(&cp);
    let around: Vec<usize> =
        (0..cp.creases.len()).filter(|&i| cp.creases[i].v0 == v || cp.creases[i].v1 == v).collect();
    let mut input = cp.clone();
    for &i in &around {
        input.creases[i].assignment = Mountain;
    }
    let free: Vec<bool> = (0..cp.creases.len()).map(|i| !around.contains(&i)).collect();
    let r = assign(&input, free);
    assert_eq!(r.units, 0, "no se busca");
    let AssignVerdict::Unsatisfiable { culprits } = &r.verdict else {
        panic!("debia ser Unsatisfiable: {:?}", r.verdict)
    };
    let p = [cp.vertices[v].position.x, cp.vertices[v].position.y];
    assert_eq!(culprits[0].geom, CulpritGeom::Point(p), "{culprits:?}");
    assert_eq!(culprits[0].cause, CulpritCause::Maekawa);
}

fn interior_degree_4(cp: &CreasePattern) -> usize {
    (0..cp.vertices.len())
        .find(|&v| {
            !cp.vertices[v].is_boundary
                && cp.creases.iter().filter(|c| c.v0 == v || c.v1 == v).count() == 4
        })
        .expect("un interior de grado 4")
}

#[test]
fn un_vertice_que_no_cumple_kawasaki_es_el_culpable_y_no_se_busca() {
    let mut cp = erased(&doc_cp(generators::miura(3, 3, 0.9, 0.6, 0.5)));
    let v = interior_degree_4(&cp);
    cp.vertices[v].position.x += 0.013;
    cp.vertices[v].position.y -= 0.007;
    let p = [cp.vertices[v].position.x, cp.vertices[v].position.y];
    let r = assign(&cp, all_free(&cp));
    assert_eq!(r.units, 0);
    let AssignVerdict::NotFlat { culprits } = &r.verdict else {
        panic!("debia ser NotFlat: {:?}", r.verdict)
    };
    // Mover el vertice tambien descuadra los angulos de sus vecinos: el movido esta entre los
    // culpables de Kawasaki (no necesariamente el primero: van por residuo).
    assert_eq!(culprits[0].cause, CulpritCause::Kawasaki, "{culprits:?}");
    assert!(
        culprits
            .iter()
            .any(|c| c.cause == CulpritCause::Kawasaki && c.geom == CulpritGeom::Point(p)),
        "{culprits:?}"
    );
    assert!(
        culprits.iter().all(|c| matches!(
            c.cause,
            CulpritCause::Kawasaki | CulpritCause::OddDegree | CulpritCause::Holonomy
        )),
        "solo causas geometricas: {culprits:?}"
    );
}

/// El MISMO patron con otra numeracion (vertices, pliegues y caras barajados, extremos girados).
fn shuffled(cp: &CreasePattern, seed: u64) -> CreasePattern {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut next = move |n: usize| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s % n as u64) as usize
    };
    let perm = |n: usize, next: &mut dyn FnMut(usize) -> usize| {
        let mut p: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            p.swap(i, next(i + 1));
        }
        p
    };
    let pv = perm(cp.vertices.len(), &mut next);
    let mut inv = vec![0; pv.len()];
    for (new, &old) in pv.iter().enumerate() {
        inv[old] = new;
    }
    let mut out = cp.clone();
    out.vertices = pv.iter().map(|&o| cp.vertices[o].clone()).collect();
    out.creases = perm(cp.creases.len(), &mut next)
        .iter()
        .map(|&o| {
            let mut c = cp.creases[o].clone();
            c.v0 = inv[c.v0];
            c.v1 = inv[c.v1];
            if next(2) == 1 {
                std::mem::swap(&mut c.v0, &mut c.v1);
            }
            c
        })
        .collect();
    out.faces = perm(cp.faces.len(), &mut next)
        .iter()
        .map(|&o| {
            let mut f = cp.faces[o].clone();
            f.vertices.iter_mut().for_each(|v| *v = inv[*v]);
            let r = next(f.vertices.len().max(1));
            f.vertices.rotate_left(r);
            f
        })
        .collect();
    out
}

/// La asignacion por GEOMETRIA de cada pliegue (sus extremos), ordenada.
fn by_geometry(cp: &CreasePattern, a: &[CreaseAssignment]) -> Vec<([u64; 4], u8)> {
    let mut out: Vec<([u64; 4], u8)> = cp
        .creases
        .iter()
        .zip(a)
        .map(|(c, &x)| {
            let (p, q) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
            let (p, q) = if (p.x, p.y) <= (q.x, q.y) { (p, q) } else { (q, p) };
            ([p.x.to_bits(), p.y.to_bits(), q.x.to_bits(), q.y.to_bits()], x as u8)
        })
        .collect();
    out.sort();
    out
}

#[test]
fn la_asignacion_no_depende_de_la_numeracion() {
    for (name, cp) in [
        ("miura_4x4", doc_cp(generators::miura(4, 4, 0.9, 0.6, 0.5))),
        ("waterbomb_3", doc_cp(generators::waterbomb(3, 1.0))),
    ] {
        let cp = erased(&cp);
        let base = assigned(assign(&cp, all_free(&cp)));
        let base_geo = by_geometry(&cp, &base.assignment);
        for seed in [1, 2, 5] {
            let other = shuffled(&cp, seed);
            let a = assigned(assign(&other, all_free(&other)));
            assert_eq!(by_geometry(&other, &a.assignment), base_geo, "{name} barajado {seed}");
            assert_eq!((a.distinct, a.exact), (base.distinct, base.exact), "{name} {seed}");
        }
    }
}

#[test]
fn cancelar_corta_y_el_tope_agotado_es_demasiado_caro() {
    let cp = erased(&doc_cp(generators::miura(4, 4, 0.9, 0.6, 0.5)));
    let req = AssignRequest::new(3, cp.clone(), all_free(&cp));
    // Se consulta antes de cada paso: cancelado, no hay informe ni trabajo.
    let mut seen = 0;
    let out = run_assign(&req, |_, _| seen += 1, || false);
    assert!(out.is_none());
    assert_eq!(seen, 0, "nada se calcula");
    let mut capped = req.clone();
    capped.work_cap = Some(0);
    let r = run_assign(&capped, |_, _| {}, || true).unwrap();
    assert!(
        matches!(r.verdict, AssignVerdict::TooExpensive { explored: 0, .. }),
        "{:?}",
        r.verdict
    );
}

#[test]
fn el_worker_atiende_la_peticion_de_asignar_y_sigue_atendiendo_la_figura() {
    let cp = erased(&doc_cp(generators::miura(2, 2, 0.9, 0.6, 0.5)));
    let req = AssignRequest::new(11, cp.clone(), all_free(&cp));
    let bytes = encode(&req);
    assert_eq!(decode::<AssignRequest>(&bytes).unwrap(), req);
    assert!(decode::<FigureRequest>(&bytes).map_or(true, |f| f.protocol != PROTOCOL));
    let mut out = Vec::new();
    serve_request(&bytes, || 0.0, |b| out.push(decode::<WorkerMsg>(&b).unwrap()));
    match out.last() {
        Some(WorkerMsg::Assigned { job: 11, report }) => {
            assert_eq!(report, &assign(&cp, all_free(&cp)).with_job(11));
            assert!(matches!(report.verdict, AssignVerdict::Assigned(_)));
        }
        other => panic!("debia acabar en Assigned: {other:?}"),
    }
    // Una peticion de figura sigue siendo una figura.
    let fig = FigureRequest { protocol: PROTOCOL, job: 12, cp, work_cap: None, thickness: None };
    let mut out = Vec::new();
    serve_request(&encode(&fig), || 0.0, |b| out.push(decode::<WorkerMsg>(&b).unwrap()));
    assert!(matches!(out.last(), Some(WorkerMsg::Done { job: 12, .. })), "{out:?}");
    // Y una de asignar con otro protocolo no se calcula.
    let mut old = AssignRequest::new(13, erased(&crane()), vec![]);
    old.protocol = PROTOCOL - 1;
    let mut out = Vec::new();
    serve_request(&encode(&old), || 0.0, |b| out.push(decode::<WorkerMsg>(&b).unwrap()));
    assert!(matches!(out.as_slice(), [WorkerMsg::Crashed { job: Some(13), .. }]), "{out:?}");
}

#[test]
fn la_asignacion_del_informe_va_en_la_numeracion_de_entrada() {
    let cp = erased(&doc_cp(generators::waterbomb(3, 1.0)));
    let a = assigned(assign(&cp, all_free(&cp)));
    for (i, (c, &x)) in cp.creases.iter().zip(&a.assignment).enumerate() {
        assert_eq!(c.assignment.is_fold(), x.is_fold(), "pliegue {i}");
        if c.assignment.is_fold() {
            assert!(matches!(x, Mountain | Valley));
        } else {
            assert_eq!(x, c.assignment, "lo que no es pliegue no cambia");
        }
    }
}

/// El camino del editor: el DOCUMENTO sin asignacion (todos sus trazos a monte), su patron, el
/// calculo, la aplicacion a los trazos (partiendo los que cambian a mitad) y el patron que sale
/// del documento da figura certificada.
#[test]
fn del_documento_sin_asignacion_al_documento_que_pliega() {
    use editor_core::assign_apply::apply_assignment;
    use engine::planar::SegmentAssignment;
    let docs = vec![
        ("miura_3x3", generators::miura(3, 3, 0.9, 0.6, 0.5).unwrap()),
        ("waterbomb_3", generators::waterbomb(3, 1.0).unwrap()),
        ("tree_star_5", generators::tree_star(5, 1.0).unwrap()),
        ("grulla", editor_core::import::document_from_crease_pattern(&crane(), 4).unwrap()),
    ];
    for (name, mut doc) in docs {
        let ids: Vec<u64> = doc.elements().iter().map(|e| e.id).collect();
        doc.set_assignment_bulk(&ids, SegmentAssignment::Mountain);
        let cp = doc.to_crease_pattern().unwrap();
        assert!(!figure_certified(&cp), "{name}: todo monte no pliega");
        let a = assigned(assign(&cp, all_free(&cp)));
        let applied = apply_assignment(&mut doc, &cp, &a.assignment);
        assert!(applied.changed > 0, "{name}");
        assert_eq!(applied.locked, 0);
        let back = doc.to_crease_pattern().unwrap();
        assert!(figure_certified(&back), "{name}: el documento asignado no pliega ({applied:?})");
    }
}

#[test]
fn el_calculo_a_trozos_da_lo_mismo_que_de_una_vez() {
    let cp = erased(&doc_cp(generators::waterbomb(3, 1.0)));
    let req = AssignRequest::new(5, cp.clone(), all_free(&cp));
    let whole = run_assign(&req, |_, _| {}, || true).unwrap();
    let mut run = figure_protocol::AssignRun::new(req);
    let (mut steps, mut last) = (0, 0);
    let report = loop {
        match run.step(1) {
            figure_protocol::AssignStep::Running { units, .. } => {
                assert!(units >= last, "progreso monotono");
                last = units;
                steps += 1;
            }
            figure_protocol::AssignStep::Done(r) => break *r,
        }
    };
    assert!(steps > 3, "se puede repartir entre fotogramas: {steps}");
    assert_eq!(report, whole);
}

/// Los FOLD del corpus local (nunca van al repo).
fn local_fold(name: &str) -> Option<CreasePattern> {
    let dir =
        std::env::var_os("ORIGAMI_FOLD_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| {
            std::path::PathBuf::from(r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0")
        });
    let text = std::fs::read_to_string(dir.join(format!("{name}.fold"))).ok()?;
    formats::fold::from_fold(&text).ok().map(|f| f.cp)
}

/// ¿`a` es la asignacion de `cp` o su volteo global (en los pliegues)?
fn same_up_to_flip(cp: &CreasePattern, a: &[CreaseAssignment]) -> (bool, bool) {
    let folds: Vec<(CreaseAssignment, CreaseAssignment)> = cp
        .creases
        .iter()
        .zip(a)
        .filter(|(c, _)| c.assignment.is_fold())
        .map(|(c, &x)| (c.assignment, x))
        .collect();
    let same = folds.iter().all(|(o, x)| o == x);
    let flipped = folds.iter().all(|(o, x)| o != x);
    (same, flipped)
}

/// Tabla medida del corpus: cada patron con TODA su asignacion borrada.
#[test]
#[ignore = "medicion: tabla del corpus (incluye el corpus local si esta)"]
fn tabla_del_corpus() {
    let mut rows = corpus();
    for name in ["genericman16", "bookman", "hutao"] {
        match local_fold(name) {
            Some(cp) => rows.push((name, cp)),
            None => eprintln!("SALTADO: {name}.fold no esta"),
        }
    }
    eprintln!("| patron | pliegues libres | tiempo | veredicto | soluciones | = original salvo volteo | figura certifica |");
    eprintln!("|---|---|---|---|---|---|---|");
    for (name, cp) in rows {
        let input = erased(&cp);
        let free = input.creases.iter().filter(|c| c.assignment.is_fold()).count();
        let t = std::time::Instant::now();
        let mut req = AssignRequest::new(7, input.clone(), all_free(&input));
        req.work_cap = std::env::var("ASSIGN_CAP").ok().and_then(|s| s.parse().ok());
        let r = run_assign(&req, |_, _| {}, || true).expect("sin cancelar");
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let (verdict, sols, same, cert) = match &r.verdict {
            AssignVerdict::Assigned(a) => {
                let (same, flip) = same_up_to_flip(&cp, &a.assignment);
                let same = if same {
                    "si (igual)"
                } else if flip {
                    "si (volteada)"
                } else {
                    "no"
                };
                let sols = format!("{}{}", a.distinct, if a.exact { "" } else { "+" });
                let cert = figure_certified(&applied(&input, &a.assignment));
                ("asignado".to_string(), sols, same, if cert { "si" } else { "NO" })
            }
            other => {
                let s = format!("{other:?}");
                (s.chars().take(80).collect(), "-".to_string(), "-", "-")
            }
        };
        eprintln!(
            "| {name} | {free} | {ms:.1} ms | {verdict} | {sols} | {same} | {cert} | (unidades {})",
            r.units
        );
    }
}
