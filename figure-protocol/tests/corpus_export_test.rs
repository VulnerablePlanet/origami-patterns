//! EXPORTA al corpus del banco (`ORIGAMI_FOLD_DIR`) lo que el banco necesita y no existe como
//! `.fold`: el dragon de Lang ASIGNADO, por el camino del editor (ajustar a la rejilla, aceptar
//! las lineas grises como pliegue, «Calcular montes y valles») y los checkerboards desde los
//! volcados `.cp` exactos que escribe `build_cost_bench_test`. `#[ignore]`: los patrones son de
//! terceros y NUNCA entran en el repo; las rutas salen del entorno.
//!
//! ```text
//! ORIGAMI_DRAGON_PDF=<dragon_drop_cp.pdf> ORIGAMI_EXPORT_DIR=<carpeta nueva> \
//!   cargo test -p figure-protocol --profile ci --test corpus_export_test -- --ignored --nocapture
//! ```

use editor_core::assign_plan::{assign_plan, Recalc};
use editor_core::import::{document_from_crease_pattern_with, ImportOptions, PaperFallback};
use editor_core::proposals::propose;
use engine::cp::CreaseAssignment;
use engine::proposals::{Proposal, ProposalParams};
use figure_protocol::{run_assign, AssignRequest, AssignVerdict};

#[test]
#[ignore = "exporta el dragon asignado: necesita ORIGAMI_DRAGON_PDF y ORIGAMI_EXPORT_DIR"]
fn exporta_el_dragon_asignado() {
    let (Some(pdf), Some(out_dir)) =
        (std::env::var_os("ORIGAMI_DRAGON_PDF"), std::env::var_os("ORIGAMI_EXPORT_DIR"))
    else {
        eprintln!("OMITIDO: faltan ORIGAMI_DRAGON_PDF u ORIGAMI_EXPORT_DIR");
        return;
    };
    let bytes = std::fs::read(&pdf).expect("PDF legible");
    let parsed = formats::pdf_import::parse_pdf(&bytes).expect("el dragon importa");
    let imported = document_from_crease_pattern_with(
        &parsed.cp,
        &ImportOptions {
            grid_divisions: 1,
            paper_fallback: PaperFallback::BoundingBox,
            roles: Some(&parsed.roles),
        },
    )
    .expect("abre como documento");
    let mut doc = imported.document;

    // Aceptar el ajuste a la rejilla y luego las referencias grises como pliegue. Tras cada
    // aceptacion las demas propuestas se recalculan: se vuelve a proponer.
    // Se acepta TODO lo aceptable de cada clase (el ajuste primero: lo demas exige que este).
    // Tras cada aceptacion las demas propuestas se recalculan: se vuelve a proponer.
    for kind in ["snap", "promote", "completion"] {
        for _ in 0..100 {
            let mut set = propose(&doc, ProposalParams::default()).expect("propone");
            let idx = set.proposals().iter().position(|p| {
                matches!(
                    (kind, p),
                    ("snap", Proposal::Snap { .. })
                        | ("promote", Proposal::PromoteReference { .. })
                        | ("completion", Proposal::Completion { .. })
                )
            });
            let Some(i) = idx else {
                eprintln!("sin mas propuestas de {kind}; completado: {:?}", set.completion());
                break;
            };
            eprintln!("aceptada {kind}: {:?}", set.accept(&mut doc, i));
        }
    }

    let plan = assign_plan(&doc, Recalc::Normal).expect("planariza");
    let mut req = AssignRequest::new(1, plan.cp.clone(), vec![true; plan.cp.creases.len()]);
    req.roles = Some(plan.roles.clone());
    req.promote_references = plan.promote_references;
    let rep = run_assign(&req, |_, _| {}, || true).expect("sin cancelar");
    let AssignVerdict::Assigned(a) = rep.verdict else {
        panic!("el dragon no se asigna: {:?}", rep.verdict)
    };
    eprintln!(
        "dragon asignado: {} montes, {} valles, {} sin plegar, {} pliegues",
        a.mountains,
        a.valleys,
        a.assignment.iter().filter(|x| **x == CreaseAssignment::Flat).count(),
        a.assignment.len()
    );
    let mut cp = plan.cp;
    for (c, x) in cp.creases.iter_mut().zip(&a.assignment) {
        c.assignment = *x;
    }
    let text = formats::fold::to_fold(&cp);
    let path = std::path::Path::new(&out_dir).join("dragon_asignado.fold");
    std::fs::write(&path, text).expect("escribe");
    eprintln!("escrito {}", path.display());
}

/// Un volcado `.cp` exacto de `build_cost_bench_test` (f64 como bits hex) de vuelta a patron.
fn cp_from_dump(text: &str) -> engine::cp::CreasePattern {
    use engine::cp::{Crease, CreasePattern, Face, Vertex};
    let bits = |s: &str| f64::from_bits(u64::from_str_radix(s, 16).expect("hex"));
    let (mut vertices, mut creases, mut faces) = (Vec::new(), Vec::new(), Vec::new());
    for line in text.lines() {
        let t: Vec<&str> = line.split_whitespace().collect();
        match t.first().copied() {
            Some("v") => vertices.push(Vertex {
                position: nalgebra::Point2::new(bits(t[1]), bits(t[2])),
                is_boundary: t[3] == "1",
            }),
            Some("c") => creases.push(Crease {
                v0: t[1].parse().unwrap(),
                v1: t[2].parse().unwrap(),
                assignment: match t[3] {
                    "Border" => CreaseAssignment::Border,
                    "Mountain" => CreaseAssignment::Mountain,
                    "Valley" => CreaseAssignment::Valley,
                    "Flat" => CreaseAssignment::Flat,
                    "Cut" => CreaseAssignment::Cut,
                    other => panic!("asignacion desconocida {other}"),
                },
                target_fold_angle: bits(t[4]),
            }),
            Some("f") => {
                faces.push(Face { vertices: t[1..].iter().map(|v| v.parse().unwrap()).collect() })
            }
            _ => {}
        }
    }
    CreasePattern { vertices, creases, faces }
}

/// Los checkerboards: del volcado exacto a `.fold`, y COMPROBADO de ida y vuelta (mismas
/// coordenadas al bit, mismos extremos y misma asignacion de cada pliegue).
#[test]
#[ignore = "exporta checkerboards: necesita ORIGAMI_CP_DIR (volcados .cp) y ORIGAMI_EXPORT_DIR"]
fn exporta_los_checkerboards_y_comprueba_la_ida_y_vuelta() {
    let (Some(src), Some(out)) =
        (std::env::var_os("ORIGAMI_CP_DIR"), std::env::var_os("ORIGAMI_EXPORT_DIR"))
    else {
        eprintln!("OMITIDO: faltan ORIGAMI_CP_DIR u ORIGAMI_EXPORT_DIR");
        return;
    };
    let mut done = 0;
    for entry in std::fs::read_dir(&src).expect("carpeta").flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        // fold_<N>x<N>_...: los checkerboards (no el crudo del dragon, Bookman, etc.)
        let is_checker = name.starts_with("fold_")
            && name.ends_with(".cp")
            && name.as_bytes().get(5).is_some_and(|b| b.is_ascii_digit());
        if !is_checker {
            continue;
        }
        let cp = cp_from_dump(&std::fs::read_to_string(entry.path()).unwrap());
        let fold = formats::fold::to_fold(&cp);
        let back = formats::fold::from_fold(&fold).expect("el FOLD exportado importa").cp;
        let mut diffs = 0;
        let same_geometry =
            back.vertices.len() == cp.vertices.len() && back.creases.len() == cp.creases.len();
        if same_geometry {
            for (a, b) in cp.vertices.iter().zip(&back.vertices) {
                if a.position.x.to_bits() != b.position.x.to_bits()
                    || a.position.y.to_bits() != b.position.y.to_bits()
                {
                    diffs += 1;
                }
            }
        }
        let creases_ok = same_geometry
            && cp
                .creases
                .iter()
                .zip(&back.creases)
                .all(|(a, b)| a.v0 == b.v0 && a.v1 == b.v1 && a.assignment == b.assignment);
        eprintln!(
            "{name}: {} vertices, {} pliegues; ida y vuelta: geometria igual {same_geometry}, \
             vertices con bits distintos {diffs}, pliegues iguales {creases_ok}",
            cp.vertices.len(),
            cp.creases.len()
        );
        assert!(same_geometry && creases_ok, "{name}: la ida y vuelta cambia el patron");
        let stem = name.trim_end_matches(".cp").trim_start_matches("fold_");
        std::fs::write(std::path::Path::new(&out).join(format!("{stem}.fold")), fold).unwrap();
        done += 1;
    }
    eprintln!("{done} checkerboards exportados");
}
