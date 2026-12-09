//! 5.8b — MEDICIÓN del dragón de Lang de punta a punta: import con roles + propuestas del lote 4
//! aplicadas en el test + `InterpretJob` con el `work_cap` por defecto (400) y con 4000
//! («insistir»). Todo `#[ignore]`: el PDF es de un tercero (`ORIGAMI_FIXTURES`, `dragon.pdf`).
//!
//! ```text
//! ORIGAMI_FIXTURES=<carpeta> ORIGAMI_REPS=3 cargo test -p formats --profile ci \
//!     --test dragon_interpretar_test -- --ignored --nocapture
//! ```
//!
//! Vive en `formats` (no en `engine`) porque necesita el import. El planarizado se hace con
//! `engine::planar` directamente (como el criterio de Maekawa del import), no por el documento:
//! todavía no guarda el rol por trazo (lote 6), así que los roles se reparten a los tramos
//! planarizados por GEOMETRÍA (el tramo de la salida cae sobre un único trazo de la entrada).

use engine::assignment::job::{
    InterpretJob, InterpretOutcome, InterpretParams, InterpretPhase, InterpretStatus,
};
use engine::assignment::role::CreaseRole;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::planar::{planarize_with_border, Segment, SegmentAssignment};
use engine::proposals::{
    Lattice, Proposal, ProposalJob, ProposalOutcome, ProposalParams, ProposalPhase, ProposalStatus,
};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

type P = (f64, f64);

fn bytes_del_dragon() -> Option<Vec<u8>> {
    let dir = std::env::var_os("ORIGAMI_FIXTURES")?;
    std::fs::read(std::path::Path::new(&dir).join("dragon.pdf")).ok()
}

fn reps() -> usize {
    std::env::var("ORIGAMI_REPS").ok().and_then(|v| v.parse().ok()).unwrap_or(3)
}

fn ms(d: Duration) -> String {
    format!("{:.1} ms", d.as_secs_f64() * 1e3)
}

fn mediana(mut xs: Vec<Duration>) -> Duration {
    xs.sort();
    xs[xs.len() / 2]
}

/// Un trazo de la entrada: el segmento, su rol y su marcador M/V (o `Unfolded` si es una
/// referencia sin promover).
#[derive(Clone)]
struct Trazo {
    seg: Segment,
    rol: CreaseRole,
}

fn dist_punto_segmento(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t =
        if l2 <= 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) };
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

/// Planariza los trazos sobre la caja y reparte los roles a los tramos de la salida.
fn armar(caja: &[P; 4], trazos: &[Trazo]) -> Result<(CreasePattern, Vec<CreaseRole>), String> {
    let segs: Vec<Segment> = trazos.iter().map(|t| t.seg).collect();
    let cp = planarize_with_border(caja, &segs).map_err(|e| format!("planarizado: {e}"))?;
    let mut roles = Vec::with_capacity(cp.creases.len());
    for c in &cp.creases {
        let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
        if c.assignment == CreaseAssignment::Border {
            roles.push(CreaseRole::Border);
            continue;
        }
        let m = ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let (mejor, d) = trazos
            .iter()
            .enumerate()
            .map(|(i, t)| (i, dist_punto_segmento(m, t.seg.p1, t.seg.p2)))
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .ok_or("sin trazos")?;
        if d > 1e-6 {
            return Err(format!("un tramo planarizado no cae sobre ningun trazo (d={d})"));
        }
        roles.push(trazos[mejor].rol);
    }
    Ok((cp, roles))
}

/// El import del dragón como trazos, la caja del papel (la de los pliegues, como la
/// `BoundingBox` del editor) y cuántos trazos hay por rol.
fn cargar() -> Option<([P; 4], Vec<Trazo>)> {
    let bytes = bytes_del_dragon()?;
    let out = formats::pdf_import::parse_pdf(&bytes).expect("el dragon importa");
    let mut trazos = Vec::new();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (c, &rol) in out.cp.creases.iter().zip(&out.roles) {
        let (a, b) = (out.cp.vertices[c.v0].position, out.cp.vertices[c.v1].position);
        let (p1, p2) = ((a.x, a.y), (b.x, b.y));
        let assignment = match c.assignment {
            CreaseAssignment::Mountain => SegmentAssignment::Mountain,
            CreaseAssignment::Valley => SegmentAssignment::Valley,
            CreaseAssignment::Flat => SegmentAssignment::Unfolded,
            _ => continue, // el borde lo pone la caja
        };
        if c.assignment != CreaseAssignment::Flat {
            for p in [p1, p2] {
                x0 = x0.min(p.0);
                x1 = x1.max(p.0);
                y0 = y0.min(p.1);
                y1 = y1.max(p.1);
            }
        }
        trazos.push(Trazo { seg: Segment { p1, p2, assignment }, rol });
    }
    let caja = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];

    // Los extremos del GRIS quedan a un pelo de los pliegues (el import no los cura a
    // proposito: no mueve geometria de un trazo que no pliega) y `planar` rechaza un pliegue
    // colgante. Aqui se pegan al vertice (o al trazo) a menos de la tolerancia del curado del
    // import (5e-4 del dibujo): lo que el editor tendra que hacer al promover una referencia.
    let tol = ((x1 - x0).max(y1 - y0)) * 5e-4;
    let anclas: Vec<Segment> =
        trazos.iter().filter(|t| t.rol != CreaseRole::Reference).map(|t| t.seg).collect();
    let mut pegados = 0;
    for t in trazos.iter_mut().filter(|t| t.rol == CreaseRole::Reference) {
        for p in [&mut t.seg.p1, &mut t.seg.p2] {
            let mut mejor: Option<(P, f64)> = None;
            for s in &anclas {
                for q in [s.p1, s.p2] {
                    let d = ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
                    if d <= tol && mejor.is_none_or(|(_, md)| d < md) {
                        mejor = Some((q, d));
                    }
                }
            }
            if mejor.is_none() {
                for s in &anclas {
                    let (q, d) = proyectar(*p, s.p1, s.p2);
                    if d <= tol && mejor.is_none_or(|(_, md)| d < md) {
                        mejor = Some((q, d));
                    }
                }
            }
            if let Some((q, d)) = mejor {
                if d > 0.0 {
                    pegados += 1;
                }
                *p = q;
            }
        }
    }
    eprintln!("extremos del gris pegados a un vertice/trazo a menos de {tol:.3}: {pegados} de 4");
    Some((caja, trazos))
}

fn proyectar(p: P, a: P, b: P) -> (P, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t =
        if l2 <= 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) };
    let q = (a.0 + t * dx, a.1 + t * dy);
    (q, ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt())
}

/// La rejilla del dragón: el número de divisiones (iguales en los dos ejes) que deja MÁS
/// vértices a menos de 0,1 celdas de un punto de la rejilla. Provisional hasta que el lote 8
/// traiga `infer_noisy_lattice`.
fn inferir_rejilla(caja: &[P; 4], cp: &CreasePattern) -> (Lattice, usize, f64) {
    let (w, h) = (caja[1].0 - caja[0].0, caja[2].1 - caja[0].1);
    let mut mejor = (0usize, 0.0f64);
    for n in 8..=40usize {
        let (cx, cy) = (w / n as f64, h / n as f64);
        let cerca = cp
            .vertices
            .iter()
            .filter(|v| {
                let (fx, fy) = ((v.position.x - caja[0].0) / cx, (v.position.y - caja[0].1) / cy);
                (fx - fx.round()).abs() <= 0.1 && (fy - fy.round()).abs() <= 0.1
            })
            .count() as f64
            / cp.vertices.len() as f64;
        // Un n multiplo de otro encaja al menos igual: gana el MENOR en empate (con holgura).
        if cerca > mejor.1 + 0.02 {
            mejor = (n, cerca);
        }
    }
    let n = mejor.0;
    (Lattice { origin: caja[0], cell: (w / n as f64, h / n as f64), diagonals: false }, n, mejor.1)
}

fn resumen(o: &InterpretOutcome) -> String {
    match o {
        InterpretOutcome::Assigned { assigned, unfolded, unchecked, rounds } => format!(
            "Assigned (libres {}, M {}, V {}, sin plegar {}, sin comprobar {unchecked}, rondas {rounds})",
            assigned.free, assigned.mountains, assigned.valleys, unfolded.len()
        ),
        InterpretOutcome::NotFlat { vertices, unchecked } => {
            format!("NotFlat ({} vertices, sin comprobar {unchecked})", vertices.len())
        }
        InterpretOutcome::LocallyUnsat { vertices } => {
            format!("LocallyUnsat ({} vertices)", vertices.len())
        }
        InterpretOutcome::Unsatisfiable { rounds, .. } => format!("Unsatisfiable (rondas {rounds})"),
        InterpretOutcome::Global(g) => format!("Global({g:?})").chars().take(160).collect(),
        InterpretOutcome::TooExpensive { stage, explored } => {
            format!("TooExpensive (etapa {stage:?}, explorado {explored})")
        }
    }
}

/// Un `InterpretJob` entero con `step(1)`, midiendo cada FASE por separado.
fn correr(
    cp: &CreasePattern,
    roles: &[CreaseRole],
    params: InterpretParams,
) -> (InterpretOutcome, u64, Duration, BTreeMap<String, (u64, Duration)>) {
    let mut job = InterpretJob::new(cp, roles, params).expect("entrada bien formada");
    let mut fases: BTreeMap<String, (u64, Duration)> = BTreeMap::new();
    let (mut unidades, t0) = (0u64, Instant::now());
    loop {
        let t = Instant::now();
        let st = job.step(1);
        let dt = t.elapsed();
        unidades += 1;
        let fase = match &st {
            InterpretStatus::Running { phase, .. } => format!("{phase:?}"),
            // La unidad que TERMINA pertenece a la fase en la que estaba: se le suma a la última.
            InterpretStatus::Done(_) => {
                fases.keys().last().cloned().unwrap_or_else(|| "Tables".into())
            }
        };
        let e = fases.entry(fase).or_default();
        e.0 += 1;
        e.1 += dt;
        if let InterpretStatus::Done(o) = st {
            return (o, unidades, t0.elapsed(), fases);
        }
    }
}

/// Las propuestas del lote 4 sobre (cp, roles, rejilla), por fases.
fn proponer(
    cp: &CreasePattern,
    roles: &[CreaseRole],
    lattice: Lattice,
) -> (ProposalOutcome, Duration, BTreeMap<String, (u64, Duration)>) {
    let mut job =
        ProposalJob::new(cp, roles, Some(lattice), ProposalParams::default()).expect("ok");
    let mut fases: BTreeMap<String, (u64, Duration)> = BTreeMap::new();
    let t0 = Instant::now();
    loop {
        let t = Instant::now();
        let st = job.step(1);
        let dt = t.elapsed();
        let fase = match &st {
            ProposalStatus::Running { phase, .. } => format!("{phase:?}"),
            ProposalStatus::Done(_) => "fin".to_string(),
        };
        let e = fases.entry(fase).or_default();
        e.0 += 1;
        e.1 += dt;
        if let ProposalStatus::Done(o) = st {
            return (o, t0.elapsed(), fases);
        }
    }
}

fn cerca(a: P, b: P, tol: f64) -> bool {
    (a.0 - b.0).abs() <= tol && (a.1 - b.1).abs() <= tol
}

#[test]
#[ignore = "medicion: necesita ORIGAMI_FIXTURES (dragon.pdf)"]
fn medir_dragon_de_punta_a_punta() {
    let Some((caja, trazos)) = cargar() else {
        eprintln!("ORIGAMI_FIXTURES sin definir: se omite");
        return;
    };
    let (base, roles0) = armar(&caja, &trazos).expect("el dragon planariza");
    let por_rol = |roles: &[CreaseRole]| {
        let mut m: BTreeMap<String, usize> = BTreeMap::new();
        for r in roles {
            *m.entry(format!("{r:?}")).or_default() += 1;
        }
        m
    };
    eprintln!(
        "dragon planarizado: {} vertices, {} pliegues, {} caras; roles {:?}",
        base.vertices.len(),
        base.creases.len(),
        base.faces.len(),
        por_rol(&roles0)
    );

    // ---- Sin propuestas: el cálculo de hoy sobre lo importado. ----
    let (o, u, t, fases) = correr(&base, &roles0, InterpretParams::default());
    eprintln!("[sin propuestas, tope 400] {} | unidades {u} | {}", resumen(&o), ms(t));
    for (f, (n, d)) in &fases {
        eprintln!("    fase {f}: {n} unidades, {}", ms(*d));
    }

    // Por QUE no pliega: motivo de cada vertice sin tupla permitida.
    if let InterpretOutcome::NotFlat { vertices, .. } = &o {
        let mut motivos: BTreeMap<String, usize> = BTreeMap::new();
        for v in vertices {
            let clave = match &v.reason {
                engine::assignment::table::EmptyReason::OddDegree { .. } => {
                    "grado impar".to_string()
                }
                engine::assignment::table::EmptyReason::Kawasaki { residual } => {
                    let g = residual.to_degrees();
                    let tramo = if g <= 1e-4 {
                        "<= 1e-4 grados"
                    } else if g <= 0.1 {
                        "(1e-4, 0,1] grados"
                    } else {
                        "> 0,1 grados"
                    };
                    format!("Kawasaki {tramo}")
                }
                otro => format!("{otro:?}"),
            };
            *motivos.entry(clave).or_default() += 1;
        }
        eprintln!("    motivos de NotFlat: {motivos:?}");
    }

    // ---- Propuestas del lote 4. ----
    let (lattice, n_div, frac) = inferir_rejilla(&caja, &base);
    let lejos: Vec<f64> = base
        .vertices
        .iter()
        .map(|v| {
            let fx = (v.position.x - caja[0].0) / lattice.cell.0;
            let fy = (v.position.y - caja[0].1) / lattice.cell.1;
            (fx - fx.round()).abs().max((fy - fy.round()).abs())
        })
        .filter(|d| *d > 0.1)
        .collect();
    eprintln!(
        "vertices a MAS de 0,1 celdas de la rejilla (el ajuste no se propone si hay alguno): {} (max {:.2} celdas)",
        lejos.len(),
        lejos.iter().cloned().fold(0.0, f64::max)
    );
    eprintln!(
        "rejilla inferida: {n_div} divisiones, celda {:.3} x {:.3}, {:.1} % de los vertices a <= 0,1 celdas",
        lattice.cell.0,
        lattice.cell.1,
        frac * 100.0
    );
    let mut tiempos_prop = Vec::new();
    let mut salida = None;
    let mut fases_prop = BTreeMap::new();
    for _ in 0..reps() {
        let (o, t, f) = proponer(&base, &roles0, lattice);
        tiempos_prop.push(t);
        salida = Some(o);
        fases_prop = f;
    }
    let prop = salida.unwrap();
    eprintln!("ProposalJob: mediana {} ({} reps)", ms(mediana(tiempos_prop)), reps());
    for (f, (n, d)) in &fases_prop {
        eprintln!("    fase {f}: {n} unidades, {}", ms(*d));
    }
    eprintln!("  completacion: {:?}", prop.completion);
    for p in &prop.proposals {
        match p {
            Proposal::Snap { moves, kawasaki_before, kawasaki_after } => eprintln!(
                "  Snap: {} movimientos, Kawasaki {kawasaki_before} -> {kawasaki_after}",
                moves.len()
            ),
            Proposal::PromoteReference { creases, requires_snap } => {
                eprintln!(
                    "  PromoteReference: {} tramos (requires_snap {requires_snap})",
                    creases.len()
                )
            }
            Proposal::Completion { segments, requires_snap } => {
                eprintln!("  Completion: {} tramos (requires_snap {requires_snap})", segments.len())
            }
        }
    }

    // ---- Aplicarlas TODAS. ----
    let tol = (caja[1].0 - caja[0].0) * 1e-7;
    let mut aplicados = trazos.clone();
    let mut promover = false;
    let mover: Vec<(P, P)> = prop
        .proposals
        .iter()
        .filter_map(|p| match p {
            Proposal::Snap { moves, .. } => Some(moves.iter().map(|m| (m.from, m.to))),
            _ => None,
        })
        .flatten()
        .collect();
    for t in aplicados.iter_mut() {
        for p in [&mut t.seg.p1, &mut t.seg.p2] {
            if let Some((_, to)) = mover.iter().find(|(from, _)| cerca(*from, *p, tol)) {
                *p = *to;
            }
        }
    }
    for p in &prop.proposals {
        match p {
            Proposal::Snap { .. } => {}
            Proposal::PromoteReference { .. } => promover = true,
            Proposal::Completion { segments, .. } => {
                for &(a, b) in segments {
                    aplicados
                        .push(Trazo { seg: Segment::valley(a, b), rol: CreaseRole::Completion });
                }
            }
        }
    }
    if promover {
        // La referencia promovida entra con marcador M/V (el dominio lo pone el rol).
        for t in aplicados.iter_mut().filter(|t| t.rol == CreaseRole::Reference) {
            t.seg.assignment = SegmentAssignment::Valley;
        }
    }
    let (cp1, roles1) = match armar(&caja, &aplicados) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("NO SE PUDO REHACER EL PATRON CON LAS PROPUESTAS: {e}");
            return;
        }
    };
    eprintln!(
        "dragon con propuestas aplicadas: {} vertices, {} pliegues, {} caras; roles {:?}; promover referencias: {promover}",
        cp1.vertices.len(),
        cp1.creases.len(),
        cp1.faces.len(),
        por_rol(&roles1)
    );

    // ---- InterpretJob de punta a punta, con tope por defecto (400) y con 4000. ----
    for (nombre, cap) in [("tope por defecto (400)", None), ("insistir (4000)", Some(4000u64))] {
        let mut params = InterpretParams { promote_references: promover, ..Default::default() };
        if let Some(c) = cap {
            params.assign.work_cap = Some(c);
        }
        let mut tiempos = Vec::new();
        let mut ultimo = None;
        for _ in 0..reps() {
            let r = correr(&cp1, &roles1, params);
            tiempos.push(r.2);
            ultimo = Some(r);
        }
        let (o, u, _, fases) = ultimo.unwrap();
        eprintln!(
            "[{nombre}] {} | unidades {u} | mediana {} de {} reps (min {}, max {})",
            resumen(&o),
            ms(mediana(tiempos.clone())),
            reps(),
            ms(*tiempos.iter().min().unwrap()),
            ms(*tiempos.iter().max().unwrap())
        );
        for (f, (n, d)) in &fases {
            eprintln!("    fase {f}: {n} unidades, {}", ms(*d));
        }
        let _ = (InterpretPhase::Tables, ProposalPhase::Snap);
    }
}
