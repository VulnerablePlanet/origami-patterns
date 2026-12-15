//! 11.1 y 11.2 — MEDICIONES para la PARADA C (no cambian ninguna constante).
//!
//! `calibrar_ajuste_a_rejilla` (11.1): por patrón del corpus, la rejilla con ruido que infiere
//! `editor_core::grid_inference::infer_noisy_lattice` (familias y subdivisión), el movimiento
//! máximo que pediría el ajuste, cuántos grupos de vértices se FUNDIRÍAN si se llevara cada
//! vértice a su punto de rejilla, Kawasaki antes y después, y si `ProposalJob` ofrece el ajuste
//! con cada umbral candidato (`SNAP_MAX_MOVE_CELLS`). Criterio de la tarea: cero propuestas en lo
//! que ya pliega (se ASERTA), el dragón recibe la oferta, «todo o nada». En el dragón, además, el
//! detalle de los grupos que se fundirían, el ajuste por EXTREMOS de trazo (el de la medición de
//! noviembre) y la receta de noviembre de punta a punta con las dos polaridades.
//!
//! `medir_sat_conflictos_reales` (11.2, nativo): µs por conflicto del SAT sobre las instancias
//! reales y la rebanada más lenta con `SAT_SLICE`.
//!
//! ```text
//! ORIGAMI_FIXTURES=<carpeta con dragon.pdf> cargo test -p formats --profile ci //!     --test calibracion_test -- --ignored --nocapture --test-threads 1
//! ```
//!
//! Fixtures de terceros, SOLO LECTURA y fuera del repo: `ORIGAMI_FIXTURES` (el dragón),
//! `ORIGAMI_FOLD_DIR` (Bookman, GenericMan16, Hu Tao; por defecto la carpeta del corpus del
//! usuario) y `CRANE_FOLD` (la grulla). El que falte se omite con un aviso. Miura y waterbomb
//! salen de los generadores. Vive en `formats` porque necesita el import.

use editor_core::assign_apply::crease_elements;
use editor_core::document::EditorDocument;
use editor_core::grid_inference::{infer_noisy_lattice, Seg};
use editor_core::import::{document_from_crease_pattern_with, ImportOptions, PaperFallback};
use engine::assignment::job::{InterpretJob, InterpretOutcome, InterpretParams, InterpretStatus};
use engine::assignment::role::CreaseRole;
use engine::assignment::table::{EmptyReason, LOCAL_ANGLE_TOLERANCE};
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::planar::{planarize_with_border, Segment, SegmentAssignment};
use engine::proposals::{
    Lattice, Proposal, ProposalJob, ProposalOutcome, ProposalParams, ProposalStatus,
    SNAP_MAX_MOVE_CELLS,
};
use formats::registry::{ImportOutcome, Scope, REGISTRY};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

type P = (f64, f64);

/// Umbrales candidatos (celdas de la rejilla SUBDIVIDIDA, como el motor).
const CANDIDATOS: [f64; 6] = [0.05, 0.1, 0.15, 0.2, 0.3, 0.5];

fn documento(bytes: &[u8], nombre: &str) -> Option<EditorDocument> {
    let p = match REGISTRY.import(bytes, Some(nombre), Scope::Pattern) {
        Ok(ImportOutcome::Pattern(p)) => p,
        otro => {
            eprintln!("[{nombre}] no importa como patron: {:?}", otro.err());
            return None;
        }
    };
    let opciones = ImportOptions {
        grid_divisions: 1,
        paper_fallback: PaperFallback::BoundingBox,
        roles: p.roles.as_deref(),
    };
    match document_from_crease_pattern_with(&p.cp, &opciones) {
        Ok(i) => Some(i.document),
        Err(e) => {
            eprintln!("[{nombre}] no abre como documento: {e:?}");
            None
        }
    }
}

fn leer(ruta: &Path) -> Option<Vec<u8>> {
    match std::fs::read(ruta) {
        Ok(b) => Some(b),
        Err(_) => {
            eprintln!("SALTADO: no existe {}", ruta.display());
            None
        }
    }
}

/// El corpus disponible: (nombre, documento).
fn corpus() -> Vec<(String, EditorDocument)> {
    let mut casos = Vec::new();
    if let Some(dir) = std::env::var_os("ORIGAMI_FIXTURES") {
        if let Some(b) = leer(&Path::new(&dir).join("dragon.pdf")) {
            if let Some(d) = documento(&b, "dragon.pdf") {
                casos.push(("dragon".to_string(), d));
            }
        }
    } else {
        eprintln!("SALTADO: ORIGAMI_FIXTURES sin definir (dragon)");
    }
    let crane = std::env::var_os("CRANE_FOLD")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\sergi\Downloads\crane.fold"));
    if let Some(b) = leer(&crane) {
        if let Some(d) = documento(&b, "crane.fold") {
            casos.push(("grulla".to_string(), d));
        }
    }
    let fold_dir = std::env::var_os("ORIGAMI_FOLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0"));
    for n in ["bookman", "genericman16", "hutao"] {
        let nombre = format!("{n}.fold");
        if let Some(b) = leer(&fold_dir.join(&nombre)) {
            if let Some(d) = documento(&b, &nombre) {
                casos.push((n.to_string(), d));
            }
        }
    }
    for (c, r) in [(3, 3), (4, 4)] {
        // β 0,9, el de las cifras medidas. Hasta la 11.0c el β 1,2 (el que se usó hasta la
        // PARADA C) salía mal asignado del generador y no plegaba; desde la 11.0c pliega también,
        // y `no_regresion_generados` lo cubre.
        let d = editor_core::generators::miura(c, r, 0.9, 0.6, 1.0).expect("Miura valido");
        casos.push((format!("miura {c}x{r}"), d));
    }
    for n in [3, 4] {
        let d = editor_core::generators::waterbomb(n, 1.0).expect("waterbomb valido");
        casos.push((format!("waterbomb {n}"), d));
    }
    casos
}

/// El rol de cada pliegue del CP del documento: el de su trazo (los bordes, `Border`).
fn roles_del_cp(doc: &EditorDocument, cp: &CreasePattern) -> Vec<CreaseRole> {
    crease_elements(doc, cp)
        .into_iter()
        .map(|owner| match owner.and_then(|id| doc.element(id)) {
            Some(e) => e.info.role,
            None => CreaseRole::Border,
        })
        .collect()
}

fn nearest(l: &Lattice, p: P) -> (P, (i64, i64)) {
    let (i, j) = (((p.0 - l.origin.0) / l.cell.0).round(), ((p.1 - l.origin.1) / l.cell.1).round());
    ((l.origin.0 + i * l.cell.0, l.origin.1 + j * l.cell.1), (i as i64, j as i64))
}

fn pos(cp: &CreasePattern, v: usize) -> P {
    (cp.vertices[v].position.x, cp.vertices[v].position.y)
}

fn dist(a: P, b: P) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Pliegues que PLIEGAN incidentes en `v` (sin borde ni `Flat`).
fn pliegues_de(cp: &CreasePattern, v: usize) -> Vec<usize> {
    cp.vertex_star(v).into_iter().filter(|&c| cp.creases[c].assignment.is_fold()).collect()
}

fn residuo(cp: &CreasePattern, v: usize) -> f64 {
    let mut angulos: Vec<f64> = pliegues_de(cp, v)
        .iter()
        .map(|&c| {
            let k = &cp.creases[c];
            let otro = if k.v0 == v { k.v1 } else { k.v0 };
            let (a, b) = (pos(cp, v), pos(cp, otro));
            (b.1 - a.1).atan2(b.0 - a.0)
        })
        .collect();
    if angulos.len() < 2 {
        return 0.0;
    }
    angulos.sort_by(f64::total_cmp);
    let n = angulos.len();
    let sectores: Vec<f64> = (0..n)
        .map(|k| {
            let s = angulos[(k + 1) % n] - angulos[k];
            if k + 1 == n {
                s + std::f64::consts::TAU
            } else {
                s
            }
        })
        .collect();
    // `|Σ (−1)^i α_i|`, la métrica de `engine::flat_fold` (privada del motor).
    sectores.iter().enumerate().map(|(i, s)| if i % 2 == 0 { *s } else { -*s }).sum::<f64>().abs()
}

/// (Kawasaki roto en vértices interiores de grado PAR, vértices interiores de grado IMPAR),
/// contando solo pliegues que pliegan: lo que cuenta el ajuste del motor (con la tolerancia
/// de las tablas).
fn defectos(cp: &CreasePattern) -> (usize, usize) {
    let (mut k, mut impar) = (0, 0);
    for v in cp.interior_vertices() {
        let g = pliegues_de(cp, v).len();
        if g == 0 {
            continue;
        }
        if g % 2 == 1 {
            impar += 1;
        } else if residuo(cp, v) > LOCAL_ANGLE_TOLERANCE {
            k += 1;
        }
    }
    (k, impar)
}

/// Vértices interiores de grado par con residuo de Kawasaki por encima de `tol` (radianes).
fn kawasaki_sobre(cp: &CreasePattern, tol: f64) -> usize {
    cp.interior_vertices()
        .filter(|&v| {
            let g = pliegues_de(cp, v).len();
            g > 0 && g.is_multiple_of(2) && residuo(cp, v) > tol
        })
        .count()
}

fn interpretar(cp: &CreasePattern, roles: &[CreaseRole]) -> InterpretOutcome {
    let mut job = InterpretJob::new(cp, roles, InterpretParams::default()).expect("roles 1:1");
    loop {
        if let InterpretStatus::Done(o) = job.step(u64::MAX) {
            return o;
        }
    }
}

fn resumen(o: &InterpretOutcome) -> String {
    match o {
        InterpretOutcome::NotFlat { vertices, .. } => {
            let mut m: BTreeMap<&str, usize> = BTreeMap::new();
            for v in vertices {
                let k = match v.reason {
                    EmptyReason::OddDegree { .. } => "impar",
                    EmptyReason::Kawasaki { residual } if residual.to_degrees() <= 0.1 => {
                        "Kawasaki<=0,1g"
                    }
                    EmptyReason::Kawasaki { .. } => "Kawasaki>0,1g",
                    EmptyReason::Assignment => "asignacion",
                };
                *m.entry(k).or_default() += 1;
            }
            format!("NotFlat {m:?}")
        }
        InterpretOutcome::LocallyUnsat { vertices } => format!("LocallyUnsat ({})", vertices.len()),
        InterpretOutcome::Assigned { assigned, unfolded, rounds, .. } => format!(
            "Assigned (M {}, V {}, sin plegar {}, rondas {rounds})",
            assigned.mountains,
            assigned.valleys,
            unfolded.len()
        ),
        InterpretOutcome::Unsatisfiable { rounds, .. } => {
            format!("Unsatisfiable (rondas {rounds})")
        }
        InterpretOutcome::Global(g) => format!("Global({g:?})").chars().take(120).collect(),
        InterpretOutcome::TooExpensive { stage, explored } => {
            format!("TooExpensive ({stage:?}, {explored})")
        }
    }
}

fn proponer(cp: &CreasePattern, roles: &[CreaseRole], l: Lattice, umbral: f64) -> ProposalOutcome {
    let p = ProposalParams { snap_max_move_cells: umbral, ..ProposalParams::default() };
    let mut job = ProposalJob::new(cp, roles, Some(l), p).expect("roles 1:1");
    loop {
        if let ProposalStatus::Done(o) = job.step(u64::MAX) {
            return o;
        }
    }
}

fn snap_de(o: &ProposalOutcome) -> Option<String> {
    o.proposals.iter().find_map(|p| match p {
        Proposal::Snap { moves, kawasaki_before, kawasaki_after } => Some(format!(
            "SI ({} movimientos, Kawasaki {kawasaki_before} -> {kawasaki_after})",
            moves.len()
        )),
        _ => None,
    })
}

/// Un pliegue de la entrada como trazo: segmento y rol.
#[derive(Clone, Copy)]
struct Trazo {
    seg: Segment,
    rol: CreaseRole,
}

fn dist_punto_segmento(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t =
        if l2 <= 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) };
    dist(p, (a.0 + t * dx, a.1 + t * dy))
}

/// Los pliegues de `cp` como trazos (sin bordes: los pone el contorno del papel), cada extremo
/// pasado por `mover`; los de largo cero (fundidos) se pierden.
fn trazos(cp: &CreasePattern, roles: &[CreaseRole], mover: &dyn Fn(usize) -> P) -> Vec<Trazo> {
    cp.creases
        .iter()
        .zip(roles)
        .filter_map(|(c, &rol)| {
            let assignment = match c.assignment {
                CreaseAssignment::Mountain => SegmentAssignment::Mountain,
                CreaseAssignment::Valley => SegmentAssignment::Valley,
                CreaseAssignment::Flat => SegmentAssignment::Unfolded,
                _ => return None,
            };
            let (p1, p2) = (mover(c.v0), mover(c.v1));
            (dist(p1, p2) > 0.0).then_some(Trazo { seg: Segment { p1, p2, assignment }, rol })
        })
        .collect()
}

/// Planariza los trazos dentro del papel y reparte los roles por GEOMETRÍA.
fn armar(borde: &[P], ts: &[Trazo]) -> Result<(CreasePattern, Vec<CreaseRole>), String> {
    let segs: Vec<Segment> = ts.iter().map(|t| t.seg).collect();
    let cp = planarize_with_border(borde, &segs).map_err(|e| format!("planarizado: {e}"))?;
    let mut roles = Vec::with_capacity(cp.creases.len());
    for c in &cp.creases {
        if c.assignment == CreaseAssignment::Border {
            roles.push(CreaseRole::Border);
            continue;
        }
        let (a, b) = (pos(&cp, c.v0), pos(&cp, c.v1));
        let m = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let t = ts
            .iter()
            .min_by(|x, y| {
                dist_punto_segmento(m, x.seg.p1, x.seg.p2)
                    .total_cmp(&dist_punto_segmento(m, y.seg.p1, y.seg.p2))
            })
            .ok_or("sin trazos")?;
        roles.push(t.rol);
    }
    Ok((cp, roles))
}

/// Los vértices de `cp` agrupados por su punto de rejilla de destino (solo los grupos de 2+).
fn grupos_fundidos(cp: &CreasePattern, l: &Lattice) -> Vec<((i64, i64), Vec<usize>)> {
    let mut destino: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for v in 0..cp.vertices.len() {
        destino.entry(nearest(l, pos(cp, v)).1).or_default().push(v);
    }
    destino.into_iter().filter(|(_, g)| g.len() > 1).collect()
}

/// Detalle de un grupo que se fundiría: cada vértice con su destino, distancias, grado,
/// pliegues (rol, largo, hacia dónde) y residuo de Kawasaki.
fn detallar_grupo(cp: &CreasePattern, roles: &[CreaseRole], l: &Lattice, g: &[usize]) {
    let celda = l.cell.0.min(l.cell.1);
    for &v in g {
        let p = pos(cp, v);
        let (q, (i, j)) = nearest(l, p);
        eprintln!(
            "      v{v} ({:.3}, {:.3}) -> rejilla [{i}, {j}] = ({:.3}, {:.3}): {:.3} pt = {:.4} celdas; \
             grado {} (pliegan {}), Kawasaki {:.4} grados",
            p.0,
            p.1,
            q.0,
            q.1,
            dist(p, q),
            dist(p, q) / celda,
            cp.vertex_star(v).len(),
            pliegues_de(cp, v).len(),
            residuo(cp, v).to_degrees()
        );
        for c in cp.vertex_star(v) {
            let k = &cp.creases[c];
            let otro = if k.v0 == v { k.v1 } else { k.v0 };
            let (a, b) = (p, pos(cp, otro));
            eprintln!(
                "        pliegue {c}: {:?} {:?}, largo {:.3} pt, hacia v{otro} ({:.3}, {:.3}), angulo {:.2} grados{}",
                roles[c],
                k.assignment,
                dist(a, b),
                b.0,
                b.1,
                (b.1 - a.1).atan2(b.0 - a.0).to_degrees(),
                if g.contains(&otro) { "  <== DENTRO DEL GRUPO" } else { "" }
            );
        }
    }
    for (x, &a) in g.iter().enumerate() {
        for &b in &g[x + 1..] {
            let d = dist(pos(cp, a), pos(cp, b));
            eprintln!("      v{a}-v{b}: {d:.3} pt = {:.4} celdas", d / celda);
        }
    }
}

#[test]
#[ignore = "medicion: lee fixtures de terceros (ORIGAMI_FIXTURES, ORIGAMI_FOLD_DIR, CRANE_FOLD)"]
fn calibrar_ajuste_a_rejilla() {
    eprintln!("SNAP_MAX_MOVE_CELLS actual (provisional): {SNAP_MAX_MOVE_CELLS}");
    for (nombre, doc) in corpus() {
        let extent = doc.paper_extent();
        let cp = match doc.to_crease_pattern() {
            Ok(cp) => cp,
            Err(e) => {
                eprintln!("[{nombre}] no planariza: {e:?}");
                continue;
            }
        };
        let roles = roles_del_cp(&doc, &cp);
        let vertices: Vec<P> = (0..cp.vertices.len()).map(|v| pos(&cp, v)).collect();
        let segmentos: Vec<Seg> =
            cp.creases.iter().map(|c| (pos(&cp, c.v0), pos(&cp, c.v1))).collect();
        let (k0, i0) = defectos(&cp);
        eprintln!(
            "\n[{nombre}] papel {:.3} x {:.3}; {} vertices, {} pliegues; Kawasaki roto {k0}, impares {i0}",
            extent.0,
            extent.1,
            cp.vertices.len(),
            cp.creases.len()
        );
        eprintln!("  InterpretJob tal cual: {}", resumen(&interpretar(&cp, &roles)));
        let Some(n) = infer_noisy_lattice(extent, &vertices, &segmentos) else {
            eprintln!("  sin rejilla con ruido: el ajuste no se ofrece");
            continue;
        };
        let l = n.lattice(extent);
        let celda = l.cell.0.min(l.cell.1);
        let mov: Vec<f64> = vertices.iter().map(|&p| dist(p, nearest(&l, p).0)).collect();
        let maximo = mov.iter().copied().fold(0.0, f64::max);
        let movidos = mov.iter().filter(|&&d| d > 1e-9 * celda).count();
        eprintln!(
            "  rejilla: familias {:?}, subdivision /{}, celda {:.4} x {:.4}, diagonales {}; \
             movimiento maximo {:.4} pt = {:.4} celdas; vertices que se moverian {movidos}",
            n.families,
            n.subdivision,
            l.cell.0,
            l.cell.1,
            l.diagonals,
            maximo,
            maximo / celda
        );
        let hist: Vec<String> = CANDIDATOS
            .iter()
            .map(|&u| format!("> {u}: {}", mov.iter().filter(|&&d| d / celda > u).count()))
            .collect();
        eprintln!("  vertices por encima de cada umbral: {}", hist.join(", "));

        let fundidos = grupos_fundidos(&cp, &l);
        eprintln!(
            "  grupos que se FUNDIRIAN al llevar cada vertice a su punto: {}",
            fundidos.len()
        );

        // Ajuste TOTAL (sin umbral), con las fusiones que traiga: re-planarizado del dibujo.
        let mover = |v: usize| nearest(&l, pos(&cp, v)).0;
        match armar(&doc.paper_outline(), &trazos(&cp, &roles, &mover)) {
            Ok((aj, roles_aj)) => {
                let (k1, i1) = defectos(&aj);
                eprintln!(
                    "  ajuste total (fundiendo): {} vertices, {} pliegues; Kawasaki roto {k0} -> {k1}, impares {i0} -> {i1}; InterpretJob: {}",
                    aj.vertices.len(),
                    aj.creases.len(),
                    resumen(&interpretar(&aj, &roles_aj))
                );
            }
            Err(e) => eprintln!("  ajuste total: no se rehace ({e})"),
        }

        for &u in &CANDIDATOS {
            let o = proponer(&cp, &roles, l, u);
            // Criterio de la 11.1: lo que ya pliega (sin Kawasaki roto ni impares) no recibe
            // NINGUNA oferta de ajuste, con ningún umbral candidato.
            assert!(
                k0 + i0 > 0 || snap_de(&o).is_none(),
                "[{nombre}] umbral {u}: se ofrece ajustar un patron que ya pliega"
            );
            eprintln!(
                "  ProposalJob umbral {u}: ajuste {}; propuestas {}; completacion {}",
                snap_de(&o).unwrap_or_else(|| "NO".to_string()),
                o.proposals.len(),
                format!("{:?}", o.completion).chars().take(90).collect::<String>()
            );
        }

        // 11.1 (PARADA C) por el camino REAL del editor (`propose`: roles del documento, grises
        // pegados, rejilla inferida) con el umbral fijado: el dragón recibe la oferta de ajuste y
        // ningún otro patrón del corpus recibe ninguna.
        let set = editor_core::proposals::propose(&doc, ProposalParams::default())
            .expect("el editor calcula las propuestas");
        let ajuste = set.proposals().iter().find_map(|p| match p {
            Proposal::Snap { moves, kawasaki_before, kawasaki_after } => {
                Some((moves.len(), *kawasaki_before, *kawasaki_after))
            }
            _ => None,
        });
        eprintln!(
            "  editor (propose) umbral {SNAP_MAX_MOVE_CELLS}: ajuste {ajuste:?}; {} propuestas; completacion {}",
            set.proposals().len(),
            format!("{:?}", set.completion()).chars().take(120).collect::<String>()
        );
        assert_eq!(
            ajuste.is_some(),
            nombre == "dragon",
            "[{nombre}] oferta de ajuste por el editor: {ajuste:?}"
        );

        if nombre == "dragon" {
            dragon_por_extremos(&doc, &cp, &l);
            receta_de_noviembre(&doc, &l, false, false, true);
            receta_de_noviembre(&doc, &l, false, true, true);
            receta_de_noviembre(&doc, &l, true, false, true);
            receta_de_noviembre(&doc, &l, false, false, false);
            eprintln!("  DETALLE de los grupos que se fundirian:");
            for (ij, g) in &fundidos {
                eprintln!("    grupo en el punto de rejilla {ij:?}:");
                detallar_grupo(&cp, &roles, &l, g);
            }
        }
    }
}

/// El ajuste como lo midió la investigación de noviembre: se llevan a la rejilla los EXTREMOS de
/// los TRAZOS del documento (no los vértices del planarizado, que incluyen cruces) y se vuelve a
/// planarizar. También con una celda CUADRADA (la caja del dragón no lo es por 0,005 pt).
fn dragon_por_extremos(doc: &EditorDocument, cp: &CreasePattern, l: &Lattice) {
    let celda = l.cell.0.min(l.cell.1);
    let pliegues: Vec<(P, P, SegmentAssignment, CreaseRole)> = doc
        .elements()
        .iter()
        .filter_map(|e| match e.kind {
            editor_core::document::ElementKind::Crease { p1, p2, assignment } => {
                Some((p1, p2, assignment, e.info.role))
            }
            editor_core::document::ElementKind::Reference { .. } => None,
        })
        .collect();
    let extremos: Vec<P> = pliegues.iter().flat_map(|t| [t.0, t.1]).collect();
    let mov: Vec<f64> = extremos.iter().map(|&p| dist(p, nearest(l, p).0)).collect();
    let maximo = mov.iter().copied().fold(0.0, f64::max);
    eprintln!(
        "  POR EXTREMOS DE TRAZO (noviembre): {} trazos, movimiento maximo {:.4} pt = {:.4} celdas; por encima de 0,1: {}",
        pliegues.len(),
        maximo,
        maximo / celda,
        mov.iter().filter(|&&d| d / celda > 0.1).count()
    );
    let cuadrada = {
        let c = (l.cell.0 + l.cell.1) / 2.0;
        Lattice { origin: l.origin, cell: (c, c), diagonals: l.diagonals }
    };
    for (etiqueta, red) in [("celda de la caja", *l), ("celda CUADRADA", cuadrada)] {
        let ts: Vec<Trazo> = pliegues
            .iter()
            .filter_map(|&(a, b, assignment, rol)| {
                let (p1, p2) = (nearest(&red, a).0, nearest(&red, b).0);
                (dist(p1, p2) > 0.0).then_some(Trazo { seg: Segment { p1, p2, assignment }, rol })
            })
            .collect();
        let borde: Vec<P> = doc.paper_outline().iter().map(|&p| nearest(&red, p).0).collect();
        match armar(&borde, &ts) {
            Ok((aj, roles_aj)) => {
                let (k, i) = defectos(&aj);
                eprintln!(
                    "    {etiqueta}: {} vertices, {} pliegues; Kawasaki > 1e-6 rad: {} -> {k}; > 1e-3 rad: {} -> {}; impares {i}; InterpretJob: {}",
                    aj.vertices.len(),
                    aj.creases.len(),
                    kawasaki_sobre(cp, LOCAL_ANGLE_TOLERANCE),
                    kawasaki_sobre(cp, 1e-3),
                    kawasaki_sobre(&aj, 1e-3),
                    resumen(&interpretar(&aj, &roles_aj))
                );
            }
            Err(e) => eprintln!("    {etiqueta}: no se rehace ({e})"),
        }
    }
    // Las propuestas que vería el dragón si el ajuste por extremos con celda cuadrada estuviera
    // aceptado: el gris entra como referencia SIN promover (ajustado también).
    let mut ts: Vec<Trazo> = Vec::new();
    for e in doc.elements() {
        let (a, b, assignment, rol) = match e.kind {
            editor_core::document::ElementKind::Crease { p1, p2, assignment } => {
                (p1, p2, assignment, e.info.role)
            }
            editor_core::document::ElementKind::Reference { p1, p2 }
                if e.info.role == CreaseRole::Reference =>
            {
                (p1, p2, SegmentAssignment::Unfolded, CreaseRole::Reference)
            }
            _ => continue,
        };
        let (p1, p2) = (nearest(&cuadrada, a).0, nearest(&cuadrada, b).0);
        if dist(p1, p2) > 0.0 {
            ts.push(Trazo { seg: Segment { p1, p2, assignment }, rol });
        }
    }
    let borde: Vec<P> = doc.paper_outline().iter().map(|&p| nearest(&cuadrada, p).0).collect();
    match armar(&borde, &ts) {
        Ok((aj, roles_aj)) => {
            let t = std::time::Instant::now();
            let o = proponer(&aj, &roles_aj, cuadrada, SNAP_MAX_MOVE_CELLS);
            eprintln!(
                "    propuestas sobre el ajustado (celda cuadrada, gris sin promover), {:.1} ms: completacion {:?}",
                t.elapsed().as_secs_f64() * 1e3,
                o.completion
            );
            for p in &o.proposals {
                match p {
                    Proposal::Snap { moves, .. } => {
                        eprintln!("      Snap ({} movimientos)", moves.len())
                    }
                    Proposal::PromoteReference { creases, .. } => {
                        eprintln!("      PromoteReference ({} tramos)", creases.len())
                    }
                    Proposal::Completion { segments, .. } => {
                        let celdas: Vec<String> = segments
                            .iter()
                            .map(|(a, b)| {
                                let c = 2.0 * cuadrada.cell.0;
                                format!(
                                    "({:.2},{:.2})-({:.2},{:.2})",
                                    a.0 / c,
                                    a.1 / c,
                                    b.0 / c,
                                    b.1 / c
                                )
                            })
                            .collect();
                        eprintln!("      Completion en celdas base: {}", celdas.join(" "))
                    }
                }
            }
        }
        Err(e) => eprintln!("    propuestas sobre el ajustado: no se rehace ({e})"),
    }
}

/// La RECETA de noviembre de punta a punta (medición para la PARADA C, no la API): ajuste por
/// extremos con celda cuadrada, el gris promovido y los 3 tramos que faltan, en celdas BASE de 22:
/// (10,18)-(12,18), (10,21)-(10,22), (12,21)-(12,22). `voltear` refleja la `y` de los tramos por si
/// el marco de noviembre tenía la `y` al revés. Devuelve el veredicto y la polaridad elegida.
/// El dragón con la RECETA de noviembre, como (cp, roles): ajuste por extremos de trazo con celda
/// cuadrada, el gris como pliegue (`Reference` con marcador: hay que calcular con
/// `promote_references`) y, con `tramos`, los 3 tramos que faltan, en celdas BASE de 22:
/// (10,18)-(12,18), (10,21)-(10,22), (12,21)-(12,22). `voltear` refleja la `y` de los tramos.
fn cp_de_la_receta(
    doc: &EditorDocument,
    l: &Lattice,
    voltear: bool,
    tramos: bool,
) -> Result<(CreasePattern, Vec<CreaseRole>), String> {
    let c = (l.cell.0 + l.cell.1) / 2.0;
    let red = Lattice { origin: l.origin, cell: (c, c), diagonals: l.diagonals };
    let base = 2.0 * c; // la rejilla de trabajo es /2
    let mut ts: Vec<Trazo> = Vec::new();
    for e in doc.elements() {
        let (a, b, assignment, rol) = match e.kind {
            editor_core::document::ElementKind::Crease { p1, p2, assignment } => {
                (p1, p2, assignment, e.info.role)
            }
            editor_core::document::ElementKind::Reference { p1, p2 }
                if e.info.role == CreaseRole::Reference =>
            {
                (p1, p2, SegmentAssignment::Valley, CreaseRole::Reference)
            }
            _ => continue,
        };
        let (p1, p2) = (nearest(&red, a).0, nearest(&red, b).0);
        if dist(p1, p2) > 0.0 {
            ts.push(Trazo { seg: Segment { p1, p2, assignment }, rol });
        }
    }
    let y = |v: f64| if voltear { 22.0 - v } else { v };
    let faltan =
        [((10.0, 18.0), (12.0, 18.0)), ((10.0, 21.0), (10.0, 22.0)), ((12.0, 21.0), (12.0, 22.0))];
    for ((x0, y0), (x1, y1)) in faltan.into_iter().filter(|_| tramos) {
        ts.push(Trazo {
            seg: Segment::valley((x0 * base, y(y0) * base), (x1 * base, y(y1) * base)),
            rol: CreaseRole::Completion,
        });
    }
    let borde: Vec<P> = doc.paper_outline().iter().map(|&p| nearest(&red, p).0).collect();
    armar(&borde, &ts)
}

/// La receta de punta a punta (medición para la PARADA C): veredicto de `InterpretJob` y la
/// polaridad que elige. `otra_polaridad` cambia el NOMBRE de la paridad de cada contorno.
fn receta_de_noviembre(
    doc: &EditorDocument,
    l: &Lattice,
    voltear: bool,
    otra_polaridad: bool,
    tramos: bool,
) {
    let (aj, mut roles) = match cp_de_la_receta(doc, l, voltear, tramos) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("    receta (voltear {voltear}): no se rehace ({e})");
            return;
        }
    };
    if otra_polaridad {
        // La otra polaridad global: el SAT prueba primero P = verdadero (paridad 0 = monte), así
        // que se cambia el NOMBRE de la paridad de cada contorno y se ve si también pliega.
        for r in roles.iter_mut() {
            if let CreaseRole::Contour { parity } = r {
                *parity = 1 - *parity;
            }
        }
    }
    let params = InterpretParams { promote_references: true, ..InterpretParams::default() };
    let t = std::time::Instant::now();
    let mut job = InterpretJob::new(&aj, &roles, params).expect("roles 1:1");
    let o = loop {
        if let InterpretStatus::Done(o) = job.step(u64::MAX) {
            break o;
        }
    };
    let dt = t.elapsed();
    let polaridad = match &o {
        InterpretOutcome::Assigned { assigned, .. } => {
            let mut cuenta: BTreeMap<String, usize> = BTreeMap::new();
            for (r, a) in roles.iter().zip(&assigned.assignment) {
                if let CreaseRole::Contour { parity } = r {
                    *cuenta.entry(format!("paridad {parity} {a:?}")).or_default() += 1;
                }
            }
            format!("{cuenta:?}")
        }
        _ => "-".to_string(),
    };
    eprintln!(
        "    receta (voltear {voltear}, otra polaridad {otra_polaridad}, 3 tramos {tramos}): {} vertices, {} pliegues, impares {}; InterpretJob {} en {:.1} ms; contornos {polaridad}",
        aj.vertices.len(),
        aj.creases.len(),
        defectos(&aj).1,
        resumen(&o),
        dt.as_secs_f64() * 1e3
    );
}

/// Lo que mide [`descenso`]: el SAT REAL de una instancia, llamada a llamada.
struct Medida {
    veredicto: String,
    conflictos: u64,
    llamadas: u64,
    total: std::time::Duration,
    /// La llamada más lenta: una rebanada de `SAT_SLICE` conflictos como mucho (lo que tiene que
    /// caber en un fotograma).
    peor: std::time::Duration,
}

/// Tablas + codificación de (cp, roles) como `InterpretJob`, y un DESCENSO al mínimo
/// ([`CountDescent`], el del cálculo de propuestas) en rebanadas de `SAT_SLICE` conflictos: el
/// coste son los pliegues `Optional` que PLIEGAN (lo «sin plegar» máximo) o, si no hay ninguno,
/// los MONTES de los pliegues de M/V libre (Maekawa lo hace combinatorio). `None` si alguna
/// tabla sale vacía (no hay SAT que medir).
fn descenso(cp: &CreasePattern, roles: &[CreaseRole], promover: bool, tope: u64) -> Option<Medida> {
    use engine::assignment::domain::{crease_domain, FoldDomain, MvDomain};
    use engine::assignment::encode::{encode, CountDescent, DescentStatus, Encoding};
    use engine::assignment::job::SAT_SLICE;
    use engine::assignment::table::{TableJob, TableParams, TableStatus};

    let domains: Vec<_> = roles
        .iter()
        .zip(&cp.creases)
        .map(|(&r, c)| c.assignment.is_fold().then(|| crease_domain(r, promover)).flatten())
        .collect();
    let mut tj = TableJob::new(cp, &domains, TableParams::default()).expect("1:1");
    while tj.step(u64::MAX) != TableStatus::Done {}
    let tables = tj.into_tables().expect("hechas");
    if tables.not_flat().next().is_some() {
        return None;
    }
    let Encoding { solver, creases, activations, .. } =
        encode(cp, &domains, &tables).expect("codifica");
    let opcionales: Vec<_> = (0..cp.creases.len())
        .filter(|&i| domains[i].is_some_and(|d| d.fold == FoldDomain::Optional))
        .filter_map(|i| creases[i].map(|l| l.fold))
        .collect();
    let costes = if opcionales.is_empty() {
        (0..cp.creases.len())
            .filter(|&i| domains[i].is_some_and(|d| d.mv == MvDomain::Free))
            .filter_map(|i| creases[i].map(|l| l.mountain))
            .collect()
    } else {
        opcionales
    };
    let asunciones = activations.iter().map(|a| a.lit).collect();
    let mut d = CountDescent::new(solver, asunciones, costes, SAT_SLICE, tope);
    let (mut llamadas, mut peor) = (0u64, std::time::Duration::ZERO);
    let t0 = std::time::Instant::now();
    let veredicto = loop {
        let t = std::time::Instant::now();
        let st = d.step();
        peor = peor.max(t.elapsed());
        llamadas += 1;
        if st != DescentStatus::Running {
            break format!("{st:?}");
        }
    };
    Some(Medida { veredicto, conflictos: d.explored(), llamadas, total: t0.elapsed(), peor })
}

/// 11.2 (NATIVO; la web se mide aparte, ver apply-progress): µs por conflicto REAL del SAT sobre
/// instancias del corpus, y la rebanada más lenta con `SAT_SLICE`. De aquí salen las propuestas
/// para `SAT_SLICE`, `SAT_CONFLICT_CAP` y `MAX_ROUNDS` (no se cambian aquí).
#[test]
#[ignore = "medicion: lee fixtures de terceros (ORIGAMI_FIXTURES, ORIGAMI_FOLD_DIR, CRANE_FOLD)"]
fn medir_sat_conflictos_reales() {
    use engine::assignment::job::{MAX_ROUNDS, SAT_CONFLICT_CAP, SAT_SLICE};
    eprintln!(
        "constantes provisionales: SAT_SLICE {SAT_SLICE}, SAT_CONFLICT_CAP {SAT_CONFLICT_CAP}, MAX_ROUNDS {MAX_ROUNDS}"
    );
    let tope = SAT_CONFLICT_CAP;
    let informar = |nombre: &str, m: Option<Medida>| {
        match m {
        None => eprintln!("[{nombre}] alguna tabla vacia: sin SAT que medir"),
        Some(m) => eprintln!(
            "[{nombre}] {}: {} conflictos en {} llamadas, {:.1} ms; {:.2} us/conflicto; peor llamada {:.2} ms",
            m.veredicto,
            m.conflictos,
            m.llamadas,
            m.total.as_secs_f64() * 1e3,
            if m.conflictos > 0 {
                m.total.as_secs_f64() * 1e6 / m.conflictos as f64
            } else {
                f64::NAN
            },
            m.peor.as_secs_f64() * 1e3
        ),
    }
    };
    for (nombre, doc) in corpus() {
        let Ok(cp) = doc.to_crease_pattern() else { continue };
        let roles = roles_del_cp(&doc, &cp);
        if nombre == "dragon" {
            let vertices: Vec<P> = (0..cp.vertices.len()).map(|v| pos(&cp, v)).collect();
            let segmentos: Vec<Seg> =
                cp.creases.iter().map(|c| (pos(&cp, c.v0), pos(&cp, c.v1))).collect();
            let extent = doc.paper_extent();
            let l = infer_noisy_lattice(extent, &vertices, &segmentos)
                .expect("rejilla")
                .lattice(extent);
            for tramos in [true, false] {
                let Ok((aj, roles_aj)) = cp_de_la_receta(&doc, &l, false, tramos) else { continue };
                informar(
                    &format!("dragon receta, 3 tramos {tramos}, min plegados"),
                    descenso(&aj, &roles_aj, true, tope),
                );
                // Las vueltas SAT -> capas que de verdad hacen falta.
                let params = InterpretParams { promote_references: true, ..Default::default() };
                let mut job = InterpretJob::new(&aj, &roles_aj, params).expect("1:1");
                let o = loop {
                    if let InterpretStatus::Done(o) = job.step(u64::MAX) {
                        break o;
                    }
                };
                eprintln!("    InterpretJob: {}", resumen(&o));
            }
            continue;
        }
        // Sin roles estructurales: el mismo patrón con M/V LIBRE (el reintento «desde cero»).
        let libres: Vec<CreaseRole> = roles
            .iter()
            .map(|r| if *r == CreaseRole::MvReal { CreaseRole::Free } else { *r })
            .collect();
        informar(&format!("{nombre} libre, min montes"), descenso(&cp, &libres, false, tope));
        // Y como bisagras (todo opcional, M/V libre): el mínimo de plegados es 0 y el SAT lo
        // encuentra sin buscar; sirve de control de la propagación sola.
        let bisagras: Vec<CreaseRole> = roles
            .iter()
            .map(|r| if *r == CreaseRole::MvReal { CreaseRole::Hinge } else { *r })
            .collect();
        informar(
            &format!("{nombre} bisagras, min plegados"),
            descenso(&cp, &bisagras, false, tope),
        );
    }
}

/// Un job hasta el final, con la rebanada del SAT dada (el resto, por defecto).
fn interpretar_con(
    cp: &CreasePattern,
    roles: &[CreaseRole],
    promover: bool,
    rebanada: u64,
) -> InterpretOutcome {
    let params = InterpretParams {
        sat_slice: rebanada,
        promote_references: promover,
        ..InterpretParams::default()
    };
    let mut job = InterpretJob::new(cp, roles, params).expect("roles 1:1");
    loop {
        if let InterpretStatus::Done(o) = job.step(u64::MAX) {
            return o;
        }
    }
}

fn proponer_con(
    cp: &CreasePattern,
    roles: &[CreaseRole],
    l: Option<Lattice>,
    rebanada: u64,
) -> ProposalOutcome {
    let p = ProposalParams { sat_slice: rebanada, ..ProposalParams::default() };
    let mut job = ProposalJob::new(cp, roles, l, p).expect("roles 1:1");
    loop {
        if let ProposalStatus::Done(o) = job.step(u64::MAX) {
            return o;
        }
    }
}

/// ¿Pliega la solución de un `Assigned`? Dos comprobaciones independientes del cálculo: el
/// validador (`diagnose_flat`: ningún vértice roto por sí solo) y las CAPAS (la M/V resultante,
/// fijada entera como `MvReal`, vuelve a dar `Assigned`, es decir, tiene orden de capas).
fn verificar_que_pliega(nombre: &str, cp: &CreasePattern, o: &InterpretOutcome) {
    let InterpretOutcome::Assigned { assigned, .. } = o else { return };
    let mut plegado = cp.clone();
    for (c, &a) in plegado.creases.iter_mut().zip(&assigned.assignment) {
        c.assignment = a;
    }
    let rotos = engine::flat_diagnosis::diagnose_flat(&plegado, &Default::default())
        .issues
        .into_iter()
        .filter(|i| matches!(i, engine::flat_diagnosis::FlatIssue::LocalFlatFold { .. }))
        .count();
    assert_eq!(rotos, 0, "[{nombre}] vertices rotos en la solucion");
    let roles: Vec<CreaseRole> = plegado
        .creases
        .iter()
        .map(|c| if c.assignment.is_fold() { CreaseRole::MvReal } else { CreaseRole::Border })
        .collect();
    let capas = interpretar(&plegado, &roles);
    assert!(
        matches!(capas, InterpretOutcome::Assigned { .. }),
        "[{nombre}] la solucion no tiene capas: {}",
        resumen(&capas)
    );
    eprintln!("   [{nombre}] pliega: 0 vertices rotos y con orden de capas");
}

/// 11.2: `SAT_SLICE` pasó de 1 000 a 100 (decisión del usuario 2026-12-08). La rebanada es
/// constante del job y cambia la SECUENCIA de llamadas al solver (cada llamada re-propaga las
/// asunciones), así que se compara el resultado ENTERO (`PartialEq`: la asignación, lo «sin
/// plegar», las rondas, los conflictos explorados, las propuestas) de `InterpretJob` y
/// `ProposalJob` con la rebanada de antes y la de ahora, sobre el corpus con sus roles, con M/V
/// libre (el reintento «desde cero»), como bisagras, y el dragón con la receta.
///
/// MEDIDO (2026-12-08): la CLASE de veredicto no cambia en ninguno de los 39 casos (se aserta),
/// pero el resultado entero cambia en DOS: el dragón con la receta y los 3 tramos sale `Assigned`
/// con OTRA solución (M 163/V 169/85 sin plegar con 1 000; M 168/V 174/75 con 100) y Hu Tao como
/// bisagras, `Global(PinnedVertices)` con otros vértices. El usuario aceptó ese cambio con la
/// condición de que la solución nueva del dragón PLIEGUE: toda solución `Assigned` (con las dos
/// rebanadas) se verifica con el validador y con las capas, y los casos distintos son
/// EXACTAMENTE esos dos.
#[test]
#[ignore = "medicion: lee fixtures de terceros (ORIGAMI_FIXTURES, ORIGAMI_FOLD_DIR, CRANE_FOLD)"]
fn comparar_rebanadas_del_sat() {
    use engine::assignment::job::SAT_SLICE;
    const ANTES: u64 = 1_000;
    const DESPUES: u64 = SAT_SLICE;
    assert_eq!(DESPUES, 100, "la rebanada decidida");
    let (mut distintos, mut otra_clase) = (Vec::new(), Vec::new());
    let mut comparar = |nombre: String, iguales: bool, clase: bool, a: String, b: String| {
        eprintln!("[{nombre}] {a}");
        if !iguales {
            eprintln!("   DISTINTO con {DESPUES}: {b}");
            distintos.push(nombre.clone());
        }
        if !clase {
            otra_clase.push(nombre);
        }
    };
    for (nombre, doc) in corpus() {
        let Ok(cp) = doc.to_crease_pattern() else { continue };
        let roles = roles_del_cp(&doc, &cp);
        let extent = doc.paper_extent();
        let vertices: Vec<P> = (0..cp.vertices.len()).map(|v| pos(&cp, v)).collect();
        let segmentos: Vec<Seg> =
            cp.creases.iter().map(|c| (pos(&cp, c.v0), pos(&cp, c.v1))).collect();
        let red = infer_noisy_lattice(extent, &vertices, &segmentos).map(|n| n.lattice(extent));
        let mut casos: Vec<(String, CreasePattern, Vec<CreaseRole>, bool)> =
            vec![(format!("{nombre} con sus roles"), cp.clone(), roles.clone(), false)];
        if nombre == "dragon" {
            let l = red.expect("rejilla del dragon");
            for tramos in [true, false] {
                if let Ok((aj, r)) = cp_de_la_receta(&doc, &l, false, tramos) {
                    casos.push((format!("dragon receta, 3 tramos {tramos}"), aj, r, true));
                }
            }
        } else {
            let cambiar = |a: CreaseRole| {
                roles.iter().map(|r| if *r == CreaseRole::MvReal { a } else { *r }).collect()
            };
            casos.push((format!("{nombre} libre"), cp.clone(), cambiar(CreaseRole::Free), false));
            casos.push((
                format!("{nombre} bisagras"),
                cp.clone(),
                cambiar(CreaseRole::Hinge),
                false,
            ));
        }
        for (caso, c, r, promover) in &casos {
            let t = std::time::Instant::now();
            let a = interpretar_con(c, r, *promover, ANTES);
            let ta = t.elapsed();
            let t = std::time::Instant::now();
            let b = interpretar_con(c, r, *promover, DESPUES);
            let tb = t.elapsed();
            eprintln!(
                "   InterpretJob {:.0} ms con {ANTES}, {:.0} ms con {DESPUES}",
                ta.as_secs_f64() * 1e3,
                tb.as_secs_f64() * 1e3
            );
            verificar_que_pliega(&format!("{caso} con {ANTES}"), c, &a);
            verificar_que_pliega(&format!("{caso} con {DESPUES}"), c, &b);
            let clase = std::mem::discriminant(&a) == std::mem::discriminant(&b);
            comparar(format!("{caso}: InterpretJob"), a == b, clase, resumen(&a), resumen(&b));
            let pa = proponer_con(c, r, red, ANTES);
            let pb = proponer_con(c, r, red, DESPUES);
            let resumen_p = |o: &ProposalOutcome| {
                format!("propuestas {}, completacion {:?}", o.proposals.len(), o.completion)
                    .chars()
                    .take(200)
                    .collect::<String>()
            };
            let clases = |o: &ProposalOutcome| {
                let p: Vec<_> = o.proposals.iter().map(std::mem::discriminant).collect();
                (p, std::mem::discriminant(&o.completion))
            };
            let clase = clases(&pa) == clases(&pb);
            comparar(
                format!("{caso}: ProposalJob"),
                pa == pb,
                clase,
                resumen_p(&pa),
                resumen_p(&pb),
            );
        }
    }
    eprintln!("resultado entero distinto con {DESPUES}: {distintos:?}");
    assert!(otra_clase.is_empty(), "la rebanada cambia la CLASE de veredicto en: {otra_clase:?}");
    assert_eq!(
        distintos,
        ["dragon receta, 3 tramos true: InterpretJob", "hutao bisagras: InterpretJob"],
        "solo cambian los dos casos aceptados"
    );
}

/// Acepta TODAS las propuestas del editor (el ajuste primero), re-atadas a la huella nueva tras
/// cada una, como lo haría el usuario pulsando «Aceptar» en cada una.
fn aceptar_todo(doc: &mut EditorDocument) -> Vec<(Proposal, editor_core::proposals::Accepted)> {
    use editor_core::proposals::propose;
    let mut set = propose(doc, ProposalParams::default()).expect("propone");
    for p in set.proposals() {
        eprintln!("propuesta inicial: {}", format!("{p:?}").chars().take(140).collect::<String>());
        if let Proposal::Snap { moves, .. } = p {
            let maximo = moves.iter().map(|m| dist(m.from, m.to)).fold(0.0, f64::max);
            eprintln!("  ajuste: {} movimientos, maximo {maximo:.4} pt", moves.len());
        }
    }
    eprintln!("completacion inicial: {:?}", set.completion());
    let mut aceptadas = Vec::new();
    while !set.proposals().is_empty() {
        let i =
            set.proposals().iter().position(|p| matches!(p, Proposal::Snap { .. })).unwrap_or(0);
        let p = set.proposals()[i].clone();
        let r = set.accept(doc, i).unwrap_or_else(|e| panic!("se acepta {p:?}: {e:?}"));
        eprintln!("aceptada: {}", format!("{p:?}").chars().take(140).collect::<String>());
        aceptadas.push((p, r));
    }
    aceptadas
}

/// 11.3 — El dragón de punta a punta por el camino REAL del editor: se aceptan TODAS las
/// propuestas (el ajuste primero; luego los grises, re-atados a la huella nueva),
/// tras ellas el editor ya no propone nada, y por roles el patrón sale `Assigned` con CERO
/// vértices rotos (`diagnose_flat` sobre la asignación). La geometría queda intacta salvo lo
/// aceptado: cada trazo del autor sigue (mismo id) a ≤ `SNAP_MAX_MOVE_CELLS` celdas de donde
/// estaba, o desapareció como muñón; lo nuevo va marcado «calculado».
///
/// MEDIDO (2026-12-08): el editor ofrece el ajuste (325 vértices, Kawasaki 139 → 4) y promover
/// los DOS grises (2 pliegues cada uno: la completación mínima de 4 tramos sale entera de las
/// referencias); NO ofrece tramos nuevos (las «3 completaciones» de la spec eran la receta de
/// noviembre a mano y con el ajuste por extremos no hacen falta). Aceptado todo: 2 muñones
/// desaparecen (421 → 419 elementos), `Assigned` (M 128, V 137, 148 sin plegar) y 0 vértices
/// rotos.
#[test]
#[ignore = "medicion: necesita ORIGAMI_FIXTURES (dragon.pdf)"]
fn dragon_de_punta_a_punta() {
    use editor_core::proposals::propose;
    use engine::flat_diagnosis::{diagnose_flat, FlatIssue};
    let Some(dir) = std::env::var_os("ORIGAMI_FIXTURES") else {
        eprintln!("SALTADO: sin ORIGAMI_FIXTURES");
        return;
    };
    let Some(mut doc) =
        leer(&Path::new(&dir).join("dragon.pdf")).and_then(|b| documento(&b, "dragon"))
    else {
        return;
    };
    let original = doc.clone();
    let celda = {
        let cp = doc.to_crease_pattern().expect("el dragon importado planariza");
        let vertices: Vec<P> = (0..cp.vertices.len()).map(|v| pos(&cp, v)).collect();
        let segmentos: Vec<Seg> =
            cp.creases.iter().map(|c| (pos(&cp, c.v0), pos(&cp, c.v1))).collect();
        let l = infer_noisy_lattice(doc.paper_extent(), &vertices, &segmentos)
            .expect("rejilla")
            .lattice(doc.paper_extent());
        l.cell.0.min(l.cell.1)
    };

    let aceptadas = aceptar_todo(&mut doc);
    assert!(
        aceptadas.iter().any(|(p, _)| matches!(p, Proposal::Snap { .. })),
        "el dragon recibe el ajuste"
    );

    // Geometría intacta salvo lo aceptado.
    let mut munones = 0;
    for e in original.elements() {
        match doc.element(e.id) {
            None => munones += 1,
            Some(d) if !d.info.computed || e.info.role == CreaseRole::Reference => {
                let ((a0, b0), (a1, b1)) = (e.kind.endpoints(), d.kind.endpoints());
                let movido = dist(a0, a1).max(dist(b0, b1)) / celda;
                assert!(
                    movido <= SNAP_MAX_MOVE_CELLS + 1e-9,
                    "{:?} se movio {movido} celdas",
                    e.id
                );
            }
            Some(_) => {}
        }
    }
    let nuevos = doc.elements().iter().filter(|e| original.element(e.id).is_none()).count();
    eprintln!(
        "elementos: {} -> {}; muñones que desaparecen {munones}; nuevos {nuevos}",
        original.len(),
        doc.len()
    );
    assert!(
        doc.elements().iter().filter(|e| original.element(e.id).is_none()).all(|e| e.info.computed),
        "lo nuevo va marcado calculado"
    );

    // Por roles, con el plan del editor (las `Reference` del patrón ya están PROMOVIDAS):
    // Assigned con CERO vértices rotos.
    let plan =
        editor_core::assign_plan::assign_plan(&doc, editor_core::assign_plan::Recalc::Normal)
            .expect("lo aceptado planariza");
    assert!(plan.pending_references.is_empty(), "no quedan grises sin promover");
    let cp = plan.cp.clone();
    let mut job = InterpretJob::new(&cp, &plan.roles, plan.params()).expect("roles 1:1");
    let o = loop {
        if let InterpretStatus::Done(o) = job.step(u64::MAX) {
            break o;
        }
    };
    eprintln!("InterpretJob tras aceptar: {}", resumen(&o));
    let InterpretOutcome::Assigned { assigned, .. } = &o else {
        panic!("el dragon aceptado se resuelve: {}", resumen(&o))
    };
    let mut plegado = cp.clone();
    for (c, &a) in plegado.creases.iter_mut().zip(&assigned.assignment) {
        c.assignment = a;
    }
    let rotos: Vec<_> = diagnose_flat(&plegado, &Default::default())
        .issues
        .into_iter()
        .filter(|i| matches!(i, FlatIssue::LocalFlatFold { .. }))
        .collect();
    assert!(rotos.is_empty(), "vertices rotos tras resolver: {rotos:?}");

    let despues = propose(&doc, ProposalParams::default()).expect("propone");
    eprintln!("completacion tras aceptar: {:?}", despues.completion());
    assert!(despues.proposals().is_empty(), "tras aceptarlo todo: {:?}", despues.proposals());
}

/// 11.4 — El dragón SIN aceptar nada, por el camino real (`assign_plan` + `InterpretJob`): el
/// informe es `NotFlat` y LOCALIZA cada vértice con su motivo, y entre ellos están TODOS los
/// impares del dibujo y los de Kawasaki roto; la gris no participa (queda como referencia
/// pendiente); el documento no cambia (ni el cálculo ni las propuestas tocan nada).
#[test]
#[ignore = "medicion: necesita ORIGAMI_FIXTURES (dragon.pdf)"]
fn dragon_sin_aceptar_informe() {
    use editor_core::assign_plan::{assign_plan, Recalc};
    let Some(dir) = std::env::var_os("ORIGAMI_FIXTURES") else {
        eprintln!("SALTADO: sin ORIGAMI_FIXTURES");
        return;
    };
    let Some(doc) = leer(&Path::new(&dir).join("dragon.pdf")).and_then(|b| documento(&b, "dragon"))
    else {
        return;
    };
    let antes = serde_json::to_string(&doc).expect("serializa");
    let plan = assign_plan(&doc, Recalc::Normal).expect("planariza");
    eprintln!("grises pendientes: {}", plan.pending_references.len());
    let cp = &plan.cp;
    let mut job = InterpretJob::new(cp, &plan.roles, plan.params()).expect("roles 1:1");
    let o = loop {
        if let InterpretStatus::Done(o) = job.step(u64::MAX) {
            break o;
        }
    };
    eprintln!("veredicto: {}", resumen(&o));
    let _ = editor_core::proposals::propose(&doc, ProposalParams::default()).expect("propone");
    assert_eq!(serde_json::to_string(&doc).expect("serializa"), antes, "nada cambia");

    let InterpretOutcome::NotFlat { vertices, unchecked } = &o else {
        panic!("el dragon sin aceptar no pliega: {}", resumen(&o))
    };
    let senalados: BTreeMap<usize, EmptyReason> =
        vertices.iter().map(|v| (v.vertex, v.reason.clone())).collect();
    // Los impares y los Kawasaki rotos del DIBUJO (lo que pliega, sin la gris).
    let (mut impares, mut kawasaki) = (Vec::new(), Vec::new());
    for v in cp.interior_vertices() {
        let g = pliegues_de(cp, v).len();
        if g % 2 == 1 {
            impares.push(v);
        } else if g > 0 && residuo(cp, v) > LOCAL_ANGLE_TOLERANCE {
            kawasaki.push(v);
        }
    }
    let motivo = |v: &usize| format!("{:?}", senalados.get(v)).chars().take(40).collect::<String>();
    eprintln!(
        "señalados {} (sin comprobar {unchecked}); impares del dibujo {}: {:?}",
        senalados.len(),
        impares.len(),
        impares.iter().map(|v| (v, pos(cp, *v), motivo(v))).collect::<Vec<_>>()
    );
    eprintln!("Kawasaki roto del dibujo {}", kawasaki.len());
    // Lo señalado es lo que NO pliega con NINGUNA elección del dominio, y su motivo es el de
    // la geometría: un impar lo es con todos sus pliegues obligatorios, un Kawasaki tiene residuo.
    for (v, r) in &senalados {
        match r {
            EmptyReason::OddDegree { degree } => {
                assert_eq!(*degree % 2, 1, "v{v}");
                assert!(impares.contains(v), "v{v} impar que el dibujo no tiene");
            }
            EmptyReason::Kawasaki { residual } => {
                assert!(*residual > LOCAL_ANGLE_TOLERANCE, "v{v}: residuo {residual}");
            }
            EmptyReason::Assignment => {}
        }
    }
    // Lo que el dibujo tiene roto y NO se señala, se arregla SIN PLEGAR alguna bisagra (dominio
    // `Optional`): cada uno tiene al menos una; el informe no miente por omisión.
    let opcional = |c: usize| {
        engine::assignment::domain::crease_domain(plan.roles[c], plan.promote_references)
            .is_some_and(|d| d.fold == engine::assignment::domain::FoldDomain::Optional)
    };
    let fuera: Vec<usize> =
        impares.iter().chain(&kawasaki).copied().filter(|v| !senalados.contains_key(v)).collect();
    let sin_bisagra: Vec<usize> =
        fuera.iter().copied().filter(|&v| !pliegues_de(cp, v).into_iter().any(opcional)).collect();
    eprintln!(
        "no señalados {} (impares {}, Kawasaki {}): todos con alguna bisagra que puede no plegarse",
        fuera.len(),
        fuera.iter().filter(|v| impares.contains(v)).count(),
        fuera.iter().filter(|v| kawasaki.contains(v)).count()
    );
    assert!(sin_bisagra.is_empty(), "defectos sin señalar ni bisagra opcional: {sin_bisagra:?}");
    let impares_senalados = impares.iter().filter(|v| senalados.contains_key(v)).count();
    assert_eq!((impares.len(), impares_senalados), (10, 8), "los impares del dibujo");
}

/// `InterpretJob` con el plan del editor (las `Reference` del patrón, promovidas).
fn resolver_por_roles(
    doc: &EditorDocument,
    recalc: editor_core::assign_plan::Recalc,
) -> (CreasePattern, Vec<CreaseRole>, InterpretOutcome) {
    let plan = editor_core::assign_plan::assign_plan(doc, recalc).expect("planariza");
    let mut job = InterpretJob::new(&plan.cp, &plan.roles, plan.params()).expect("roles 1:1");
    let o = loop {
        if let InterpretStatus::Done(o) = job.step(u64::MAX) {
            break o;
        }
    };
    (plan.cp, plan.roles, o)
}

/// ¿Pliega EXACTAMENTE la M/V dibujada? Cada pliegue que se pliega pasa a `MvReal` (M/V fijada)
/// y el resto queda fuera: el cálculo no tiene nada que elegir y solo dice si hay capas.
fn pliega_tal_cual(doc: &EditorDocument) -> InterpretOutcome {
    let cp = doc.to_crease_pattern().expect("planariza");
    let roles: Vec<CreaseRole> = cp
        .creases
        .iter()
        .map(|c| if c.assignment.is_fold() { CreaseRole::MvReal } else { CreaseRole::Border })
        .collect();
    interpretar(&cp, &roles)
}

/// 11.5 — Contornos del dragón resuelto: TODOS los pliegues de contorno cumplen la regla de
/// paridad con UNA sola polaridad global (`m = P xor paridad`), y «Invertir todo» sobre el
/// documento asignado es el ESPEJO exacto: invierte todo lo plegado a la vez y el resultado
/// PLIEGA TAL CUAL, sin recalcular, con los 264 contornos en la polaridad CONTRARIA.
///
/// MEDIDO (2026-12-08): 143 trazos de contorno importados (264 pliegues tras el ajuste: uno de
/// los dos muñones que colapsa era de contorno; la spec contaba 265 antes del ajuste), 264/264
/// con la misma P. Antes «Invertir todo» invertía SOLO los contornos y la M/V tal cual no
/// plegaba (136 vértices `NotFlat` por asignación: crestas y bisagras conservaban su M/V);
/// decisión del usuario (2026-12-08): el espejo, que pliega siempre que el original plegara.
#[test]
#[ignore = "medicion: necesita ORIGAMI_FIXTURES (dragon.pdf)"]
fn dragon_contornos_paridad_265() {
    use editor_core::assign_plan::{assign_plan, Recalc};
    use editor_core::document::{ElementKind, FoldState};
    let Some(dir) = std::env::var_os("ORIGAMI_FIXTURES") else {
        eprintln!("SALTADO: sin ORIGAMI_FIXTURES");
        return;
    };
    let Some(mut doc) =
        leer(&Path::new(&dir).join("dragon.pdf")).and_then(|b| documento(&b, "dragon"))
    else {
        return;
    };
    let tramos_contorno = |d: &EditorDocument| {
        d.elements().iter().filter(|e| matches!(e.info.role, CreaseRole::Contour { .. })).count()
    };
    eprintln!("tramos de contorno importados: {}", tramos_contorno(&doc));
    aceptar_todo(&mut doc);
    let (cp, roles, o) = resolver_por_roles(&doc, Recalc::Normal);
    let InterpretOutcome::Assigned { assigned, .. } = &o else {
        panic!("el dragon aceptado se resuelve: {}", resumen(&o))
    };
    // La regla sobre los pliegues (los tramos partidos por los cruces) y sobre los trazos.
    let polaridades_de = |roles: &[CreaseRole], asignacion: &[CreaseAssignment]| {
        let mut p: BTreeMap<bool, usize> = BTreeMap::new();
        for (r, a) in roles.iter().zip(asignacion) {
            if let CreaseRole::Contour { parity } = r {
                assert!(a.is_fold(), "un contorno siempre se pliega");
                let monte = *a == CreaseAssignment::Mountain;
                *p.entry(monte ^ (*parity == 1)).or_default() += 1;
            }
        }
        p
    };
    let polaridades = polaridades_de(&roles, &assigned.assignment);
    eprintln!("pliegues de contorno por polaridad P: {polaridades:?}");
    assert_eq!(polaridades.len(), 1, "UNA sola polaridad global: {polaridades:?}");
    let (&p_antes, &contornos) = polaridades.iter().next().expect("hay contornos");

    editor_core::assign_apply::apply_assignment(&mut doc, &cp, &assigned.assignment);
    eprintln!("tramos de contorno en el documento asignado: {}", tramos_contorno(&doc));
    let tal_cual = pliega_tal_cual(&doc);
    eprintln!("documento asignado, M/V tal cual: {}", resumen(&tal_cual));
    assert!(matches!(tal_cual, InterpretOutcome::Assigned { .. }), "lo asignado pliega");

    let antes = doc.clone();
    let plegados = doc
        .elements()
        .iter()
        .filter(|e| {
            e.info.fold != FoldState::Unfolded
                && matches!(
                    e.kind,
                    ElementKind::Crease {
                        assignment: SegmentAssignment::Mountain | SegmentAssignment::Valley,
                        ..
                    }
                )
        })
        .count();
    let invertidos = doc.invert_all().expect("ninguna capa bloqueada");
    eprintln!("«Invertir todo»: {invertidos} trazos plegados invertidos");
    assert_eq!(invertidos, plegados, "«Invertir todo» invierte TODO lo plegado: el espejo");
    // El espejo: mismos trazos, mismos roles y estados; solo M↔V en lo plegado.
    for (a, b) in antes.elements().iter().zip(doc.elements()) {
        assert_eq!((a.id, a.info, a.kind.endpoints()), (b.id, b.info, b.kind.endpoints()));
        if let (
            ElementKind::Crease { assignment: x, .. },
            ElementKind::Crease { assignment: y, .. },
        ) = (a.kind, b.kind)
        {
            let plegado = a.info.fold != FoldState::Unfolded
                && matches!(x, SegmentAssignment::Mountain | SegmentAssignment::Valley);
            assert_eq!(x != y, plegado, "trazo {}: solo cambia lo plegado", a.id);
        }
    }
    let espejo = doc.to_crease_pattern().expect("planariza");
    let rotos = engine::flat_diagnosis::diagnose_flat(&espejo, &Default::default())
        .issues
        .into_iter()
        .filter(|i| matches!(i, engine::flat_diagnosis::FlatIssue::LocalFlatFold { .. }))
        .count();
    eprintln!("tras «Invertir todo», vertices rotos: {rotos}");
    assert_eq!(rotos, 0, "el espejo no rompe ningun vertice");
    let invertido = pliega_tal_cual(&doc);
    eprintln!("tras «Invertir todo», M/V tal cual: {}", resumen(&invertido));
    assert!(
        matches!(invertido, InterpretOutcome::Assigned { .. }),
        "el espejo pliega TAL CUAL, sin recalcular"
    );
    // La paridad, sobre la M/V invertida (sin resolver nada): la misma regla, la otra P.
    let plan = assign_plan(&doc, Recalc::Normal).expect("planariza");
    let asignacion: Vec<CreaseAssignment> = plan.cp.creases.iter().map(|c| c.assignment).collect();
    let despues = polaridades_de(&plan.roles, &asignacion);
    eprintln!("tras «Invertir todo», contornos por polaridad P: {despues:?}");
    assert_eq!(
        despues,
        BTreeMap::from([(!p_antes, contornos)]),
        "{contornos}/{contornos}, P contraria"
    );
}

/// Lo que GARANTIZA la 11.6 para un patrón que ya pliega, por el camino real del editor: cero
/// propuestas; el plan no es por roles (sus trazos son `MvReal`), ningún vértice falla por sí
/// solo, así que «conservando» no hay nada libre que recalcular (`NothingFree`); su M/V tal cual
/// tiene orden de capas; y el documento queda IDÉNTICO (ni un tramo ni su 3D pueden cambiar: la
/// comparación es bit a bit, más fuerte que la tolerancia de la spec).
fn no_regresion(nombre: &str, doc: &EditorDocument) {
    use editor_core::assign_plan::{assign_plan, Recalc};
    use engine::mv_assign::{AssignOutcome, AssignParams, AssignStatus, MvAssignJob};
    let antes = serde_json::to_string(doc).expect("serializa");
    let set = editor_core::proposals::propose(doc, ProposalParams::default()).expect("propone");
    assert!(set.proposals().is_empty(), "[{nombre}] propuestas: {:?}", set.proposals());
    let plan = assign_plan(doc, Recalc::Normal).expect("planariza");
    assert!(
        !engine::assignment::domain::structural_mode(Some(&plan.roles)),
        "[{nombre}] sin roles estructurales"
    );
    let rotos = engine::flat_diagnosis::diagnose_flat(&plan.cp, &Default::default())
        .issues
        .into_iter()
        .filter(|i| matches!(i, engine::flat_diagnosis::FlatIssue::LocalFlatFold { .. }))
        .count();
    assert_eq!(rotos, 0, "[{nombre}] vertices que no pliegan por si solos");
    let free = vec![false; plan.cp.creases.len()];
    let mut job = MvAssignJob::new(&plan.cp, &free, AssignParams::default());
    while job.step(u64::MAX) != AssignStatus::Done {}
    assert!(
        matches!(job.outcome(), Some(AssignOutcome::NothingFree)),
        "[{nombre}] {:?}",
        job.outcome().map(|o| format!("{o:?}").chars().take(100).collect::<String>())
    );
    let tal_cual = pliega_tal_cual(doc);
    eprintln!("[{nombre}] M/V tal cual: {}", resumen(&tal_cual));
    let InterpretOutcome::Assigned { assigned, .. } = &tal_cual else {
        panic!("[{nombre}] su M/V no pliega: {}", resumen(&tal_cual))
    };
    let dibujada: Vec<CreaseAssignment> = plan.cp.creases.iter().map(|c| c.assignment).collect();
    assert_eq!(assigned.assignment, dibujada, "[{nombre}] misma asignacion");
    assert_eq!(serde_json::to_string(doc).expect("serializa"), antes, "[{nombre}] nada cambia");
}

/// 11.6 (CI normal) — Miura (β 0,9 y β 1,2, el valor por defecto del diálogo, que pliega desde
/// la 11.0c) y waterbomb: sin regresión.
#[test]
fn no_regresion_generados() {
    for beta in [0.9, 1.2] {
        for (c, r) in [(3, 3), (4, 4)] {
            let d = editor_core::generators::miura(c, r, beta, 0.6, 1.0).expect("Miura valido");
            no_regresion(&format!("miura {c}x{r} β {beta}"), &d);
        }
    }
    for n in [3, 4] {
        let d = editor_core::generators::waterbomb(n, 1.0).expect("waterbomb valido");
        no_regresion(&format!("waterbomb {n}"), &d);
    }
}

/// 11.6 — Grulla, Bookman y GenericMan16 (corpus de terceros, fuera del repo): sin regresión.
#[test]
#[ignore = "medicion: lee fixtures de terceros (ORIGAMI_FOLD_DIR, CRANE_FOLD)"]
fn no_regresion_corpus() {
    let mut vistos = 0;
    for (nombre, doc) in corpus() {
        if ["grulla", "bookman", "genericman16"].contains(&nombre.as_str()) {
            no_regresion(&nombre, &doc);
            vistos += 1;
        }
    }
    eprintln!("patrones comprobados: {vistos}");
}

/// 11.7 — Hu Tao por el camino REAL del editor («Calcular montes y valles» conservando lo que ya
/// pliega): sin roles estructurales va por el asignador de siempre, con libres SOLO los pliegues
/// de los vértices que no pliegan por sí solos (el criterio de `free_mask` del cliente). El
/// veredicto tiene que ser `Solved` (asignado), `Unsatisfiable` o `TooExpensive`, y la M/V real
/// de todo lo que no se liberó, intacta.
///
/// MEDIDO (2026-12-08): el error de autor de (16, 10) (v499, cuatro valles, sectores 90/45/90/135)
/// es el ÚNICO vértice roto; liberados sus 4 pliegues, el asignador dice `Unsatisfiable` con
/// caras (`TacoTortilla`, en 0,0 s): ni cambiando esos cuatro pliega con el resto fijado. Por
/// roles (si se le dieran) sale `NotFlat` por asignación en ese mismo vértice.
#[test]
#[ignore = "medicion: lee fixtures de terceros (ORIGAMI_FOLD_DIR)"]
fn hu_tao_veredicto() {
    use editor_core::assign_plan::{assign_plan, Recalc};
    use engine::flat_fold::local_flat_foldability_check;
    use engine::mv_assign::{AssignOutcome, AssignParams, AssignStatus, MvAssignJob};
    let Some((_, doc)) = corpus().into_iter().find(|(n, _)| n == "hutao") else {
        eprintln!("SALTADO: sin hutao.fold");
        return;
    };
    let plan = assign_plan(&doc, Recalc::Normal).expect("planariza");
    assert!(!engine::assignment::domain::structural_mode(Some(&plan.roles)));
    assert!(plan.automatic_retry || plan.offer_ignore_file, "{plan:?}");
    let cp = &plan.cp;
    let rotos: Vec<usize> =
        match local_flat_foldability_check(cp, engine::flat_diagnosis::LOCAL_ANGLE_TOLERANCE) {
            Ok(()) => Vec::new(),
            Err(v) => v.into_iter().map(|x| x.vertex).collect(),
        };
    eprintln!(
        "vertices que no pliegan por si solos: {:?}",
        rotos.iter().map(|&v| (v, pos(cp, v))).collect::<Vec<_>>()
    );
    let free: Vec<bool> = cp
        .creases
        .iter()
        .map(|c| c.assignment.is_fold() && (rotos.contains(&c.v0) || rotos.contains(&c.v1)))
        .collect();
    eprintln!("pliegues libres: {}", free.iter().filter(|&&f| f).count());
    let t = std::time::Instant::now();
    let mut job = MvAssignJob::new(cp, &free, AssignParams::default());
    while job.step(u64::MAX) != AssignStatus::Done {}
    let o = job.into_outcome().expect("termina");
    eprintln!(
        "veredicto ({:.1} s): {}",
        t.elapsed().as_secs_f64(),
        format!("{o:?}").chars().take(300).collect::<String>()
    );
    match &o {
        AssignOutcome::Assigned(a) => {
            for (i, c) in cp.creases.iter().enumerate().filter(|&(i, _)| !free[i]) {
                assert_eq!(a.assignment[i], c.assignment, "pliegue fijado {i} cambiado");
            }
            let cambiados: Vec<usize> = (0..cp.creases.len())
                .filter(|&i| a.assignment[i] != cp.creases[i].assignment)
                .collect();
            eprintln!("pliegues cambiados (todos libres): {cambiados:?}");
        }
        AssignOutcome::Unsatisfiable(u) => {
            let caras = match u {
                engine::flat_layers::job::Unsatisfiability::Constraint(c) => c.faces.len(),
                engine::flat_layers::job::Unsatisfiability::Component { faces, .. } => faces.len(),
            };
            assert!(caras > 0, "Unsatisfiable CON caras: {u:?}");
        }
        AssignOutcome::TooExpensive { .. } => {}
        otro => panic!("veredicto fuera de la spec: {otro:?}"),
    }
}
