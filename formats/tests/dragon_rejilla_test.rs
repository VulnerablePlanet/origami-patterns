//! 8.3 — MEDICIÓN de la rejilla con ruido (`editor_core::grid_inference::infer_noisy_lattice`)
//! sobre el dragón de Lang importado POR EL DOCUMENTO (con roles, 8.1), y de si con esa rejilla
//! el `ProposalJob` del motor ya propone el ajuste y cuánto baja Kawasaki. Es una MEDICIÓN: no
//! cambia `SNAP_MAX_MOVE_CELLS` ni el criterio «todo o nada». `#[ignore]`: el PDF es de un
//! tercero (`ORIGAMI_FIXTURES`, `dragon.pdf`).
//!
//! ```text
//! ORIGAMI_FIXTURES=<carpeta> cargo test -p formats --profile ci \
//!     --test dragon_rejilla_test -- --ignored --nocapture
//! ```
//!
//! Vive en `formats` porque necesita el import (y `formats` ya depende de `editor-core`).

use editor_core::assign_apply::crease_elements;
use editor_core::document::EditorDocument;
use editor_core::grid_inference::{infer_noisy_lattice, NoisyLattice, Seg};
use editor_core::import::{document_from_crease_pattern_with, ImportOptions, PaperFallback};
use engine::assignment::job::{InterpretJob, InterpretOutcome, InterpretParams, InterpretStatus};
use engine::assignment::role::CreaseRole;
use engine::assignment::table::EmptyReason;
use engine::cp::CreasePattern;
use engine::proposals::{
    Lattice, Proposal, ProposalJob, ProposalOutcome, ProposalParams, ProposalStatus,
    SNAP_MAX_MOVE_CELLS,
};
use std::collections::BTreeMap;

fn documento_del_dragon() -> Option<EditorDocument> {
    let dir = std::env::var_os("ORIGAMI_FIXTURES")?;
    let bytes = std::fs::read(std::path::Path::new(&dir).join("dragon.pdf")).ok()?;
    let out = formats::pdf_import::parse_pdf(&bytes).expect("el dragon importa");
    let imported = document_from_crease_pattern_with(
        &out.cp,
        &ImportOptions {
            grid_divisions: 1,
            paper_fallback: PaperFallback::BoundingBox,
            roles: Some(&out.roles),
        },
    )
    .expect("el dragon abre como documento");
    Some(imported.document)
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

fn interpretar(cp: &CreasePattern, roles: &[CreaseRole]) -> InterpretOutcome {
    let mut job = InterpretJob::new(cp, roles, InterpretParams::default()).expect("roles 1:1");
    loop {
        if let InterpretStatus::Done(o) = job.step(u64::MAX) {
            return o;
        }
    }
}

fn motivos(o: &InterpretOutcome) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    if let InterpretOutcome::NotFlat { vertices, .. } = o {
        for v in vertices {
            let k = match v.reason {
                EmptyReason::OddDegree { .. } => "impar".to_string(),
                EmptyReason::Kawasaki { residual } if residual.to_degrees() <= 0.1 => {
                    "Kawasaki <= 0,1 grados".to_string()
                }
                EmptyReason::Kawasaki { .. } => "Kawasaki > 0,1 grados".to_string(),
                EmptyReason::Assignment => "asignacion".to_string(),
            };
            *m.entry(k).or_default() += 1;
        }
    }
    m
}

fn proponer(
    cp: &CreasePattern,
    roles: &[CreaseRole],
    l: Lattice,
    p: ProposalParams,
) -> ProposalOutcome {
    let mut job = ProposalJob::new(cp, roles, Some(l), p).expect("roles 1:1");
    loop {
        if let ProposalStatus::Done(o) = job.step(u64::MAX) {
            return o;
        }
    }
}

fn describir(o: &ProposalOutcome) -> String {
    let mut partes = Vec::new();
    for p in &o.proposals {
        partes.push(match p {
            Proposal::Snap { moves, kawasaki_before, kawasaki_after } => format!(
                "Snap({} movimientos, Kawasaki {kawasaki_before} -> {kawasaki_after}, max {:.3})",
                moves.len(),
                moves
                    .iter()
                    .map(|m| (m.to.0 - m.from.0).hypot(m.to.1 - m.from.1))
                    .fold(0.0, f64::max)
            ),
            Proposal::PromoteReference { creases, requires_snap } => {
                format!("Promote({} tramos, snap {requires_snap})", creases.len())
            }
            Proposal::Completion { segments, requires_snap } => {
                format!("Completion({} tramos, snap {requires_snap})", segments.len())
            }
        });
    }
    format!("[{}] completion {:?}", partes.join(", "), o.completion)
}

/// Desvío de cada vértice a la rejilla `n × n` (/1) en celdas de esa rejilla.
fn desvios(cp: &CreasePattern, (w, h): (f64, f64), nx: u32, ny: u32) -> Vec<((f64, f64), f64)> {
    let (cx, cy) = (w / f64::from(nx), h / f64::from(ny));
    cp.vertices
        .iter()
        .map(|v| {
            let (x, y) = (v.position.x, v.position.y);
            let (dx, dy) = (x - (x / cx).round() * cx, y - (y / cy).round() * cy);
            ((x, y), dx.hypot(dy) / cx.min(cy))
        })
        .collect()
}

#[test]
#[ignore = "medicion: necesita ORIGAMI_FIXTURES (dragon.pdf)"]
fn medir_rejilla_con_ruido_del_dragon() {
    let Some(doc) = documento_del_dragon() else {
        eprintln!("ORIGAMI_FIXTURES sin definir: se omite");
        return;
    };
    let extent = doc.paper_extent();
    let cp = doc.to_crease_pattern().expect("el dragon planariza (sin el gris)");
    let roles = roles_del_cp(&doc, &cp);
    let vertices: Vec<(f64, f64)> =
        cp.vertices.iter().map(|v| (v.position.x, v.position.y)).collect();
    let segments: Vec<Seg> = cp
        .creases
        .iter()
        .map(|c| {
            let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
            ((a.x, a.y), (b.x, b.y))
        })
        .collect();
    eprintln!(
        "dragon (documento): papel {:.3} x {:.3}; {} vertices, {} pliegues",
        extent.0,
        extent.1,
        cp.vertices.len(),
        cp.creases.len()
    );

    let r: NoisyLattice =
        infer_noisy_lattice(extent, &vertices, &segments).expect("el dragon tiene rejilla");
    let l = r.lattice(extent);
    eprintln!(
        "rejilla inferida: familias {:?}, subdivision /{}, celda ({:.4}, {:.4}), diagonales {}, \
         desvio maximo {:.4} celdas, fuera (> {SNAP_MAX_MOVE_CELLS}) {} de {}",
        r.families,
        r.subdivision,
        l.cell.0,
        l.cell.1,
        l.diagonals,
        r.max_deviation_cells,
        r.outliers,
        vertices.len()
    );
    for s in 1..=3u32 {
        let d = desvios(&cp, extent, r.families.vertical * s, r.families.horizontal * s);
        let dentro = d.iter().filter(|(_, x)| *x <= SNAP_MAX_MOVE_CELLS).count();
        let maximo = d.iter().map(|(_, x)| *x).fold(0.0, f64::max);
        eprintln!("  con /{s}: dentro {dentro} de {}, maximo {maximo:.4} celdas de /{s}", d.len());
        if s == r.subdivision {
            let mut fuera: Vec<_> = d.iter().filter(|(_, x)| *x > SNAP_MAX_MOVE_CELLS).collect();
            fuera.sort_by(|a, b| b.1.total_cmp(&a.1));
            for ((x, y), dv) in fuera.iter().take(12) {
                eprintln!("    fuera: ({x:.3}, {y:.3}) a {dv:.4} celdas");
            }
        }
    }

    let antes = interpretar(&cp, &roles);
    eprintln!("InterpretJob sin propuestas: motivos {:?}", motivos(&antes));

    let o = proponer(&cp, &roles, l, ProposalParams::default());
    eprintln!(
        "ProposalJob con la rejilla inferida (SNAP_MAX_MOVE_CELLS {SNAP_MAX_MOVE_CELLS}): {}",
        describir(&o)
    );
    if let Some(Proposal::Snap { moves, .. }) = o.proposals.first() {
        let mut ajustado = cp.clone();
        for m in moves {
            ajustado.vertices[m.vertex].position = nalgebra::Point2::new(m.to.0, m.to.1);
        }
        eprintln!(
            "InterpretJob con el ajuste aplicado: motivos {:?}",
            motivos(&interpretar(&ajustado, &roles))
        );
    }

    // Diagnóstico: TODOS los vértices al punto más cercano de la rejilla (lo que haría el ajuste
    // sin umbral): ¿se funden vértices? ¿cuánto baja Kawasaki?
    let mut destino: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    let mut ajustado = cp.clone();
    for (i, v) in cp.vertices.iter().enumerate() {
        let (i_x, i_y) = ((v.position.x / l.cell.0).round(), (v.position.y / l.cell.1).round());
        destino.entry((i_x as i64, i_y as i64)).or_default().push(i);
        ajustado.vertices[i].position = nalgebra::Point2::new(i_x * l.cell.0, i_y * l.cell.1);
    }
    let fundidos: Vec<&Vec<usize>> = destino.values().filter(|v| v.len() > 1).collect();
    eprintln!(
        "  ajuste sin umbral: {} puntos de rejilla reciben mas de un vertice",
        fundidos.len()
    );
    for g in fundidos.iter().take(6) {
        let ps: Vec<String> = g
            .iter()
            .map(|&i| {
                format!("({:.3}, {:.3})", cp.vertices[i].position.x, cp.vertices[i].position.y)
            })
            .collect();
        eprintln!("    funde {}", ps.join(" + "));
    }
    if fundidos.is_empty() {
        eprintln!("  ajuste sin umbral: motivos {:?}", motivos(&interpretar(&ajustado, &roles)));
    }

    // INFORMATIVO para la PARADA C (no cambia nada): el mismo umbral medido en celdas BASE.
    if r.subdivision > 1 {
        let p = ProposalParams {
            snap_max_move_cells: SNAP_MAX_MOVE_CELLS * f64::from(r.subdivision),
            ..ProposalParams::default()
        };
        let o = proponer(&cp, &roles, l, p);
        eprintln!(
            "  (informativo) umbral {SNAP_MAX_MOVE_CELLS} en celdas BASE = {:.2} de /{}: {}",
            p.snap_max_move_cells,
            r.subdivision,
            describir(&o)
        );
    }

    // El camino COMPLETO del editor (8.3b-8.4): `proposal_input` con el gris PEGADO y la rejilla
    // inferida de esa entrada, y `propose`.
    let input = editor_core::proposals::proposal_input(&doc).expect("entrada de propuestas");
    let grises = input.roles.iter().filter(|r| **r == CreaseRole::Reference).count();
    let n = input.noisy.expect("rejilla");
    eprintln!(
        "editor (gris pegado): {} vertices, {} pliegues ({grises} tramos grises); rejilla {:?} /{} fuera {} (max {:.4})",
        input.cp.vertices.len(),
        input.cp.creases.len(),
        n.families,
        n.subdivision,
        n.outliers,
        n.max_deviation_cells
    );
    let set = editor_core::proposals::propose(&doc, ProposalParams::default()).expect("propone");
    eprintln!("editor: propuestas {:?}; completion {:?}", set.proposals(), set.completion());
}
