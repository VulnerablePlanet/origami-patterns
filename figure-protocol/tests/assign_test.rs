//! Calculo de montes y valles por el protocolo: la peticion `AssignRequest`, `run_assign` (el
//! mismo bucle en el worker y en nativo, sobre la numeracion CANONICA) y su paso por
//! `serve_request`.

use editor_core::generators;
use engine::assignment::role::CreaseRole;
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::planar::{planarize, Segment};
use figure_protocol::{
    decode, encode, run_assign, run_job, serve_request, AssignReport, AssignRequest, AssignRun,
    AssignStage, AssignStep, AssignVerdict, AssignedMv, CulpritCause, CulpritGeom, FigureRequest,
    FigureVerdict, PhaseTag, StructuralInfo, WorkerMsg, PROTOCOL,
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
    shuffled_perm(cp, seed).0
}

/// Como [`shuffled`], y ademas la permutacion de pliegues (`perm[nuevo] = viejo`): lo que hace
/// falta para barajar igual cualquier dato paralelo a los pliegues (los roles).
fn shuffled_perm(cp: &CreasePattern, seed: u64) -> (CreasePattern, Vec<usize>) {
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
    let crease_perm = perm(cp.creases.len(), &mut next);
    out.creases = crease_perm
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
    (out, crease_perm)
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

// ------------------------------------------------------------ protocolo 7: los roles

/// Papel 2x2 con las dos rectas del centro y la diagonal de la esquina: con la diagonal plegada
/// el centro tiene grado 5. Rol por trazo: la diagonal es una bisagra, las demas rectas crestas y
/// el borde, borde. La unica salida es dejar la bisagra «sin plegar».
fn papel_con_bisagra() -> (CreasePattern, Vec<CreaseRole>) {
    let segs = [
        Segment::valley((1.0, 0.0), (1.0, 2.0)),
        Segment::valley((0.0, 1.0), (2.0, 1.0)),
        Segment::valley((0.0, 0.0), (1.0, 1.0)),
    ];
    let cp = planarize(2.0, &segs).expect("planariza");
    let roles = cp
        .creases
        .iter()
        .map(|c| {
            let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
            if !c.assignment.is_fold() {
                CreaseRole::Border
            } else if (a.x - b.x).abs() > 1e-9 && (a.y - b.y).abs() > 1e-9 {
                CreaseRole::Hinge
            } else {
                CreaseRole::Ridge
            }
        })
        .collect();
    (cp, roles)
}

fn structural(job: u64, cp: &CreasePattern, roles: Vec<CreaseRole>) -> AssignReport {
    let req = AssignRequest {
        roles: Some(roles),
        ..AssignRequest::new(job, cp.clone(), vec![true; cp.creases.len()])
    };
    run_assign(&req, |_, _| {}, || true).expect("sin cancelar")
}

#[test]
fn roles_siguen_permutacion_canonica() {
    let (cp, roles) = papel_con_bisagra();
    let base = assigned(structural(1, &cp, roles.clone()));
    let diagonal: Vec<usize> =
        (0..cp.creases.len()).filter(|&i| roles[i] == CreaseRole::Hinge).collect();
    assert_eq!(diagonal.len(), 1);
    assert_eq!(base.assignment[diagonal[0]], CreaseAssignment::Flat, "la bisagra queda sin plegar");
    let base_geo = by_geometry(&cp, &base.assignment);
    for seed in [1, 2, 3, 5, 8, 13] {
        let (other, perm) = shuffled_perm(&cp, seed);
        let other_roles: Vec<CreaseRole> = perm.iter().map(|&old| roles[old]).collect();
        let a = assigned(structural(2, &other, other_roles));
        assert_eq!(by_geometry(&other, &a.assignment), base_geo, "barajado {seed}");
        // La traduccion de vuelta: el indice del «sin plegar» es de la ENTRADA barajada.
        let flat: Vec<usize> = (0..other.creases.len())
            .filter(|&i| a.assignment[i] == CreaseAssignment::Flat)
            .collect();
        assert_eq!(flat.len(), 1, "barajado {seed}");
        assert_eq!(roles[perm[flat[0]]], CreaseRole::Hinge, "barajado {seed}");
        // Y el «sin plegar» del informe es ESE pliegue, en la numeracion de la entrada.
        let info = a.structural.expect("estructural");
        assert_eq!(info.unfolded, vec![flat[0] as u32], "barajado {seed}");
    }
}

#[test]
fn protocol_es_8_y_veredictos_serializan() {
    // 7 fue el salto del calculo por roles; el 8 (construir 3D en el worker) lo conserva todo.
    assert_eq!(PROTOCOL, 8, "el salto de protocolo del construir 3D en el worker");
    // La peticion con roles y la promocion de referencias hace ida y vuelta, bit a bit.
    let (cp, roles) = papel_con_bisagra();
    let req = AssignRequest {
        roles: Some(roles),
        promote_references: true,
        ..AssignRequest::new(21, cp.clone(), vec![true; cp.creases.len()])
    };
    assert_eq!(req.protocol, 8);
    let back = decode::<AssignRequest>(&encode(&req)).expect("decodifica");
    assert_eq!(back, req);
    assert_eq!(back.roles, req.roles);
    assert!(back.promote_references);
    // Y dos peticiones que solo se distinguen por los roles NO son iguales.
    let sin_roles = AssignRequest { roles: None, ..req.clone() };
    assert_ne!(sin_roles, req);
    assert_ne!(AssignRequest { promote_references: false, ..req.clone() }, req);
    // Los veredictos nuevos y ampliados viajan.
    let culprit = figure_protocol::Culprit {
        cause: CulpritCause::OddDegree,
        text: "vertice 4".to_string(),
        geom: CulpritGeom::Point([1.0, 1.0]),
    };
    let verdicts = vec![
        AssignVerdict::Assigned(Box::new(AssignedMv {
            assignment: vec![Mountain, Valley, CreaseAssignment::Flat],
            free: 2,
            pinned: 1,
            mountains: 1,
            valleys: 1,
            distinct: 2,
            exact: true,
            structural: Some(StructuralInfo { unfolded: vec![2], unchecked: 3, rounds: 4 }),
        })),
        AssignVerdict::NotFlat { culprits: vec![culprit.clone()] },
        AssignVerdict::LocallyUnsat { culprits: vec![culprit] },
        AssignVerdict::TooExpensive { size: 0, explored: 9, stage: Some(AssignStage::Rounds) },
        AssignVerdict::TooExpensive { size: 5, explored: 9, stage: None },
    ];
    for (k, verdict) in verdicts.into_iter().enumerate() {
        let msg = WorkerMsg::Assigned {
            job: k as u64,
            report: AssignReport { job: k as u64, units: 7, verdict },
        };
        assert_eq!(decode::<WorkerMsg>(&encode(&msg)).expect("decodifica"), msg, "veredicto {k}");
    }
    // Todas las etapas de un tope agotado son distintas en el cable.
    let stages = [AssignStage::Local, AssignStage::Global, AssignStage::Rounds];
    let bytes: Vec<Vec<u8>> = stages.iter().map(encode).collect();
    assert!(bytes[0] != bytes[1] && bytes[1] != bytes[2] && bytes[0] != bytes[2]);
}

// ------------------------------------------------------------ 9.3: el enrutado por roles

fn with_roles(job: u64, cp: &CreasePattern, roles: Vec<CreaseRole>) -> AssignRequest {
    AssignRequest {
        roles: Some(roles),
        ..AssignRequest::new(job, cp.clone(), vec![true; cp.creases.len()])
    }
}

/// El informe y las fases por las que paso el calculo (a trozos de una unidad).
fn run_with_phases(req: &AssignRequest) -> (AssignReport, Vec<PhaseTag>) {
    // De una unidad en una unidad: con el trozo de `run_assign` un calculo chico acabaria sin
    // dejar ver ninguna fase.
    let mut run = AssignRun::new(req.clone());
    let mut phases = Vec::new();
    loop {
        match run.step(1) {
            AssignStep::Running { phase, .. } => phases.push(phase),
            AssignStep::Done(report) => return (*report, phases),
        }
    }
}

fn is_roles_phase(p: &PhaseTag) -> bool {
    matches!(p, PhaseTag::Tables | PhaseTag::Encode | PhaseTag::Sat | PhaseTag::Global)
}

fn roles_of(cp: &CreasePattern, role: CreaseRole) -> Vec<CreaseRole> {
    cp.creases
        .iter()
        .map(|c| if c.assignment.is_fold() { role } else { CreaseRole::Border })
        .collect()
}

#[test]
fn roles_none_ruta_de_hoy() {
    let miura = doc_cp(generators::miura(3, 3, 0.9, 0.6, 0.5));
    let water = doc_cp(generators::waterbomb(3, 1.0));
    let acordeon = doc_cp(generators::accordion(4, 2, 4, 1.0));
    let mut cases: Vec<(String, CreasePattern)> = Vec::new();
    for (name, cp) in [("miura_3x3", miura), ("waterbomb_3", water), ("acordeon_4", acordeon)] {
        cases.push((format!("{name}_borrado"), erased(&cp)));
        cases.push((name.to_string(), cp));
    }
    for (name, cp) in &cases {
        for (mode, free) in [("libres", all_free(cp)), ("fijos", vec![false; cp.creases.len()])] {
            let today = AssignRequest::new(7, cp.clone(), free.clone());
            let (base, phases) = run_with_phases(&today);
            // La ruta de hoy: fases de las capas, nunca las del calculo por roles.
            assert!(!phases.iter().any(is_roles_phase), "{name} {mode}: {phases:?}");
            if let AssignVerdict::Assigned(a) = &base.verdict {
                assert_eq!(a.structural, None, "{name} {mode}");
            }
            // Una lista de roles sin ninguno estructural (todo `MvReal` o todo `Free`) es lo
            // mismo que no darla: el informe es IDENTICO al de hoy.
            for role in [CreaseRole::MvReal, CreaseRole::Free] {
                let with = AssignRequest { roles: Some(roles_of(cp, role)), ..today.clone() };
                let (report, phases) = run_with_phases(&with);
                assert!(!phases.iter().any(is_roles_phase), "{name} {mode} {role:?}");
                assert_eq!(report, base, "{name} {mode} {role:?}");
            }
        }
    }
}

#[test]
fn estructural_va_a_interpret_job() {
    let (cp, roles) = papel_con_bisagra();
    let diagonal = (0..cp.creases.len()).find(|&i| roles[i] == CreaseRole::Hinge).unwrap();
    let (report, phases) = run_with_phases(&with_roles(5, &cp, roles.clone()));
    // Pasa por las cuatro fases del calculo por roles, en orden, y por ninguna de las de capas.
    let kinds: Vec<PhaseTag> = {
        let mut k: Vec<PhaseTag> = Vec::new();
        for p in &phases {
            if k.last() != Some(p) {
                k.push(*p);
            }
        }
        k
    };
    assert_eq!(
        kinds,
        vec![PhaseTag::Tables, PhaseTag::Encode, PhaseTag::Sat, PhaseTag::Global],
        "{kinds:?}"
    );
    assert!(phases.iter().all(is_roles_phase), "{phases:?}");
    let a = assigned(report.clone());
    assert_eq!(a.assignment[diagonal], CreaseAssignment::Flat);
    assert_eq!(
        a.structural,
        Some(StructuralInfo { unfolded: vec![diagonal as u32], unchecked: 0, rounds: 1 })
    );
    assert!(report.units > 0, "las unidades del job: {}", report.units);
    // `free` se IGNORA con roles estructurales (y no hace falta que cuadre).
    let mut sin_libres = with_roles(5, &cp, roles.clone());
    sin_libres.free = vec![false; cp.creases.len()];
    assert_eq!(run_with_phases(&sin_libres).0, report);
    sin_libres.free = Vec::new();
    assert_eq!(run_with_phases(&sin_libres).0, report);
    // El MISMO patron sin roles va por la ruta de hoy y no sabe de bisagras.
    let hoy = AssignRequest::new(5, cp.clone(), vec![true; cp.creases.len()]);
    let (hoy_report, hoy_phases) = run_with_phases(&hoy);
    assert!(!hoy_phases.iter().any(is_roles_phase));
    assert!(!matches!(&hoy_report.verdict, AssignVerdict::Assigned(a) if a.structural.is_some()));
    // El calculo a trozos da lo mismo que de una vez.
    let mut run = AssignRun::new(with_roles(5, &cp, roles.clone()));
    let trozos = loop {
        if let AssignStep::Done(r) = run.step(1) {
            break *r;
        }
    };
    assert_eq!(trozos, report);
    // Una lista de roles que no cuadra con los pliegues es un fallo, no un panico.
    let mal = with_roles(5, &cp, vec![CreaseRole::Ridge]);
    let r = run_assign(&mal, |_, _| {}, || true).unwrap();
    assert!(matches!(r.verdict, AssignVerdict::Failed { .. }), "{:?}", r.verdict);
}

fn papel(bisagra: bool) -> CreasePattern {
    let mut segs =
        vec![Segment::valley((1.0, 0.0), (1.0, 2.0)), Segment::valley((0.0, 1.0), (2.0, 1.0))];
    if bisagra {
        segs.push(Segment::valley((0.0, 0.0), (1.0, 1.0)));
    }
    planarize(2.0, &segs).expect("planariza")
}

fn culprit_points(verdict: &AssignVerdict) -> Vec<(CulpritCause, Option<[f64; 2]>)> {
    let culprits = match verdict {
        AssignVerdict::NotFlat { culprits }
        | AssignVerdict::LocallyUnsat { culprits }
        | AssignVerdict::Unsatisfiable { culprits } => culprits,
        other => panic!("se esperaban culpables: {other:?}"),
    };
    culprits
        .iter()
        .map(|c| match c.geom {
            CulpritGeom::Point(p) => (c.cause, Some(p)),
            _ => (c.cause, None),
        })
        .collect()
}

#[test]
fn los_vertices_culpables_vuelven_en_la_numeracion_de_entrada() {
    // Grado impar: con la diagonal plegada el centro tiene cinco pliegues.
    let cp = papel(true);
    let roles = roles_of(&cp, CreaseRole::Ridge);
    for seed in [0, 1, 2, 3] {
        let (cp, roles) = if seed == 0 {
            (cp.clone(), roles.clone())
        } else {
            let (other, perm) = shuffled_perm(&cp, seed);
            let r = perm.iter().map(|&old| roles[old]).collect();
            (other, r)
        };
        let r = run_assign(&with_roles(1, &cp, roles), |_, _| {}, || true).unwrap();
        assert_eq!(
            culprit_points(&r.verdict),
            vec![(CulpritCause::OddDegree, Some([1.0, 1.0]))],
            "barajado {seed}"
        );
        assert!(matches!(r.verdict, AssignVerdict::NotFlat { .. }));
    }
    // Kawasaki: cuatro rayos a 0, 40, 180 y 270 grados desde el centro.
    let segs = [
        Segment::valley((2.0, 2.0), (4.0, 2.0)),
        Segment::valley((2.0, 2.0), (4.0, 2.0 + 2.0 * 40f64.to_radians().tan())),
        Segment::valley((2.0, 2.0), (0.0, 2.0)),
        Segment::valley((2.0, 2.0), (2.0, 0.0)),
    ];
    let cp_k = planarize(4.0, &segs).expect("planariza");
    let r =
        run_assign(&with_roles(2, &cp_k, roles_of(&cp_k, CreaseRole::Ridge)), |_, _| {}, || true)
            .unwrap();
    assert!(matches!(r.verdict, AssignVerdict::NotFlat { .. }), "{:?}", r.verdict);
    assert!(
        culprit_points(&r.verdict).contains(&(CulpritCause::Kawasaki, Some([2.0, 2.0]))),
        "{:?}",
        r.verdict
    );
    // LocallyUnsat: los cuatro contornos de paridad 0 en el centro de un papel 2x2.
    let cp = papel(false);
    let roles = roles_of(&cp, CreaseRole::Contour { parity: 0 });
    let r = run_assign(&with_roles(3, &cp, roles), |_, _| {}, || true).unwrap();
    assert!(matches!(r.verdict, AssignVerdict::LocallyUnsat { .. }), "{:?}", r.verdict);
    assert_eq!(culprit_points(&r.verdict), vec![(CulpritCause::LocalFlatFold, Some([1.0, 1.0]))]);
}

/// Tira [0,largo]x[0,1] con pliegues verticales en `xs`: sus vertices son de borde, el unico
/// juez es el orden de capas.
fn tira(largo: f64, xs: &[f64]) -> CreasePattern {
    use CreaseAssignment::{Border, Valley};
    let n = xs.len();
    let mut all = vec![0.0];
    all.extend_from_slice(xs);
    all.push(largo);
    let v = |x: f64, y: f64| Vertex { position: nalgebra::Point2::new(x, y), is_boundary: true };
    let c = |v0, v1, assignment| Crease { v0, v1, assignment, target_fold_angle: 0.0 };
    let mut vertices: Vec<Vertex> = all.iter().map(|&x| v(x, 0.0)).collect();
    vertices.extend(all.iter().map(|&x| v(x, 1.0)));
    let (b, t) = (|i: usize| i, |i: usize| n + 2 + i);
    let mut creases = Vec::new();
    for i in 0..=n {
        creases.push(c(b(i), b(i + 1), Border));
        creases.push(c(t(i), t(i + 1), Border));
    }
    creases.push(c(b(0), t(0), Border));
    creases.push(c(b(n + 1), t(n + 1), Border));
    for i in 0..n {
        creases.push(c(b(i + 1), t(i + 1), Valley));
    }
    let faces = (0..=n).map(|i| Face { vertices: vec![b(i), b(i + 1), t(i + 1), t(i)] }).collect();
    CreasePattern { vertices, creases, faces }
}

#[test]
fn unsatisfiable_y_tope_agotado_por_roles() {
    // La tira de seis paneles con una bisagra: ninguna eleccion local tiene orden de capas.
    let cp = tira(9.0, &[2.0, 3.0, 5.0, 6.0, 7.0]);
    let mut roles = roles_of(&cp, CreaseRole::MvReal);
    let bisagra = cp.creases.len() - 3;
    roles[bisagra] = CreaseRole::Hinge;
    let r = run_assign(&with_roles(4, &cp, roles), |_, _| {}, || true).unwrap();
    let AssignVerdict::Unsatisfiable { culprits } = &r.verdict else {
        panic!("Unsatisfiable: {:?}", r.verdict);
    };
    assert!(!culprits.is_empty());
    assert!(culprits.iter().all(|c| c.cause == CulpritCause::UnsatisfiableFace));
    assert!(culprits.iter().all(|c| matches!(c.geom, CulpritGeom::Polygon(_))));
    // Un tope de trabajo de las capas agotado es `TooExpensive` en la etapa global, NUNCA
    // `Unsatisfiable`.
    let segs: Vec<Segment> = [1.0, 2.0, 3.0]
        .iter()
        .flat_map(|&k| [Segment::valley((k, 0.0), (k, 4.0)), Segment::valley((0.0, k), (4.0, k))])
        .collect();
    let cp = planarize(4.0, &segs).expect("planariza");
    let mut req = with_roles(6, &cp, roles_of(&cp, CreaseRole::Ridge));
    let normal = run_assign(&req, |_, _| {}, || true).unwrap();
    assert!(matches!(normal.verdict, AssignVerdict::Assigned(_)), "{:?}", normal.verdict);
    req.work_cap = Some(0);
    let r = run_assign(&req, |_, _| {}, || true).unwrap();
    assert!(
        matches!(r.verdict, AssignVerdict::TooExpensive { stage: Some(AssignStage::Global), .. }),
        "{:?}",
        r.verdict
    );
}

#[test]
fn la_promocion_de_referencias_viaja_en_la_peticion() {
    // La diagonal es una `Reference`: sin promover queda FUERA del calculo (no es «sin plegar»
    // por decision del calculo); promovida, participa y el calculo la deja sin plegar.
    let (cp, mut roles) = papel_con_bisagra();
    let diagonal = (0..cp.creases.len()).find(|&i| roles[i] == CreaseRole::Hinge).unwrap();
    roles[diagonal] = CreaseRole::Reference;
    let unfolded = |promote: bool| {
        let req =
            AssignRequest { promote_references: promote, ..with_roles(8, &cp, roles.clone()) };
        assigned(run_assign(&req, |_, _| {}, || true).unwrap()).structural.unwrap().unfolded
    };
    assert_eq!(unfolded(false), Vec::<u32>::new());
    assert_eq!(unfolded(true), vec![diagonal as u32]);
}

// ------------------------------------------------------------ 9.4: el reintento y MvReal

#[test]
fn sin_reintento_con_mvreal() {
    // Con una M/V real del archivo, un calculo sin solucion NO se repite desde cero a
    // escondidas: el reintento automatico no existe y queda el boton explicito.
    let cp = tira(9.0, &[2.0, 3.0, 5.0, 6.0, 7.0]);
    let mut roles = roles_of(&cp, CreaseRole::MvReal);
    let bisagra = cp.creases.len() - 3;
    roles[bisagra] = CreaseRole::Hinge;
    let req = with_roles(30, &cp, roles.clone());
    let r = run_assign(&req, |_, _| {}, || true).unwrap();
    assert!(matches!(r.verdict, AssignVerdict::Unsatisfiable { .. }), "{:?}", r.verdict);
    assert_eq!(req.retry_from_scratch(), None, "hay MvReal que pliegan");
    // Un patron todo `MvReal` (la ruta de hoy) tampoco se reintenta.
    let todo = AssignRequest {
        roles: Some(roles_of(&cp, CreaseRole::MvReal)),
        free: vec![false; cp.creases.len()],
        ..req.clone()
    };
    assert_eq!(todo.retry_from_scratch(), None);
    // El boton explicito pasa las `MvReal` a libres: ese es otro calculo, pedido por la persona.
    let explicit: Vec<CreaseRole> =
        roles.iter().map(|&r| if r == CreaseRole::MvReal { CreaseRole::Free } else { r }).collect();
    let r = run_assign(&with_roles(31, &cp, explicit), |_, _| {}, || true).unwrap();
    assert!(matches!(r.verdict, AssignVerdict::Assigned(_)), "{:?}", r.verdict);
    // Un `MvReal` que no pliega (un borde, un corte) no cuenta.
    let (papel_cp, papel_roles) = papel_con_bisagra();
    let mut sin_mv = with_roles(32, &papel_cp, papel_roles);
    sin_mv.free[0] = false;
    assert_eq!(sin_mv.retry_from_scratch(), None, "estructural sin MvReal: nada que relajar");
    // Sin roles, o con roles que no restringen, el reintento de siempre: todo libre.
    let miura = erased(&doc_cp(generators::miura(2, 2, 0.9, 0.6, 0.5)));
    let n = miura.creases.len();
    let mut fijos = vec![true; n];
    fijos[n - 1] = false;
    let conservando = AssignRequest::new(33, miura.clone(), fijos.clone());
    let retry = conservando.retry_from_scratch().expect("sin roles se puede reintentar");
    assert_eq!(retry.free, vec![true; n]);
    assert_eq!((retry.job, retry.roles.clone(), retry.work_cap), (33, None, None));
    assert_eq!(retry.cp.creases.len(), n);
    // Ya estaba todo libre: repetir seria lo mismo.
    assert_eq!(retry.retry_from_scratch(), None);
    let libres = AssignRequest { roles: Some(roles_of(&miura, CreaseRole::Free)), ..conservando };
    assert_eq!(libres.retry_from_scratch().map(|r| r.free), Some(vec![true; n]));
    // Un `MvReal` en un borde (no es un pliegue) no fija nada: no impide reintentar.
    let borde = miura.creases.iter().position(|c| !c.assignment.is_fold()).expect("borde");
    let mut roles = roles_of(&miura, CreaseRole::Free);
    roles[borde] = CreaseRole::MvReal;
    let con_borde = AssignRequest { roles: Some(roles), ..libres.clone() };
    assert!(con_borde.retry_from_scratch().is_some());
}

/// 11.8 — GARANTIZA: un vértice que no cumple Kawasaki por un residuo pequeño (en
/// (`LOCAL_ANGLE_TOLERANCE`, 0,1°], como los 117 del dragón) se EXPLICA en el informe: es ruido
/// del dibujo y lo cierra el ajuste a la rejilla si se acepta. Uno roto de verdad (40°) no
/// lleva esa explicación.
#[test]
fn residuo_117_vertices_explicado() {
    let texto = |grados: f64| {
        let d = 2.0 * grados.to_radians().tan();
        let segs = [
            Segment::valley((2.0, 2.0), (4.0, 2.0)),
            Segment::valley((2.0, 2.0), (2.0 - d, 4.0)),
            Segment::valley((2.0, 2.0), (0.0, 2.0)),
            Segment::valley((2.0, 2.0), (2.0, 0.0)),
        ];
        let cp = planarize(4.0, &segs).expect("planariza");
        let r =
            run_assign(&with_roles(1, &cp, roles_of(&cp, CreaseRole::Ridge)), |_, _| {}, || true)
                .unwrap();
        let AssignVerdict::NotFlat { culprits } = &r.verdict else {
            panic!("{grados}: {:?}", r.verdict)
        };
        let k: Vec<_> = culprits.iter().filter(|c| c.cause == CulpritCause::Kawasaki).collect();
        assert_eq!(k.len(), 1, "{grados}: {culprits:?}");
        k[0].text.clone()
    };
    // Rayo vertical inclinado 0,04° (residuo 0,08°: la suma alterna cuenta el desvío dos
    // veces) y 40° (roto de verdad).
    let ruido = texto(0.04);
    assert!(ruido.contains("ajuste a la rejilla"), "{ruido}");
    // Coherente con el aviso del cliente («corrige el dibujo o acepta una propuesta»): nombra la
    // sección «Propuestas» y no habla de «ruido» ni de Kawasaki.
    assert!(ruido.contains("«Propuestas»"), "{ruido}");
    assert!(!ruido.contains("ruido") && !ruido.contains("Kawasaki"), "{ruido}");
    let roto = texto(40.0);
    assert!(!roto.contains("ajuste a la rejilla"), "{roto}");
}
