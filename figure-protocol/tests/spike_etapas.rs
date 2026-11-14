//! SPIKE F4-T1e «plegado por etapas» (cambio `estado-plano-con-capas`): la pista de plegado
//! partida en TRAMOS entre ESTADOS PLANOS intermedios certificados (hitos).
//!
//! Arnés de medición (`#[ignore]`), no producción. Ver engram
//! `sdd/estado-plano-con-capas/spike-etapas`.
#![allow(clippy::all)]

#[path = "etapas_util/pasos.rs"]
mod pu;
#[path = "etapas_util/hitos.rs"]
mod hitos;
#[path = "etapas_util/tramo.rs"]
mod tramo;

use engine::cp::{CreaseAssignment, CreasePattern};
use hitos::*;
use pu::*;
use std::collections::BTreeSet;

fn out_dir() -> Option<String> {
    std::env::var("OUT").ok()
}

/// Lista las rectas del estado con alguna componente a un lado (candidatas a deshacer).
fn print_sided(ctx: &Ctx, h: &Hito) {
    let mut seen: BTreeSet<Vec<usize>> = BTreeSet::new();
    for c in h.folded() {
        let Some(lc) = line_comps(ctx, &h.st, c) else { continue };
        let mut hs = lc.hs.clone();
        hs.sort();
        if !seen.insert(hs.clone()) {
            continue;
        }
        let nf = ctx.cpc.faces.len();
        let mut desc = Vec::new();
        for (&comp, &s) in &lc.side {
            let faces: Vec<usize> = (0..nf).filter(|&f| lc.comp[f] == comp).collect();
            let a: f64 = faces.iter().map(|&f| face_area(&ctx.cpc, f)).sum();
            desc.push(format!("[lado {s} {:.1}% {}caras {:?}]", 100.0 * a, faces.len(), if faces.len() <= 20 { faces.clone() } else { vec![] }));
        }
        let sided = lc.side.values().any(|&s| s != 0);
        println!("   recta{} pliegues {:?}: {}", if sided { " CON LADO" } else { "" }, hs, desc.join(" "));
    }
}

/// Cadena de hitos por reflexión: `CHAIN="59,91,17,19"` (cada uno: deshacer la recta de ese
/// pliegue; `c:f` = la componente que contiene la cara f).
#[test]
#[ignore = "spike F4-T1e: hitos"]
fn etapas_hitos() {
    let (_cp, ctx) = crane();
    let chain = std::env::var("CHAIN").unwrap_or_default();
    let asg0: Vec<CreaseAssignment> = ctx.cpc.creases.iter().map(|c| c.assignment).collect();
    let mut hs: Vec<Hito> = vec![realize_hito(&ctx, "H_final", asg0, None).expect("final")];
    for tok in chain.split(',').filter(|s| !s.is_empty()) {
        let mut it = tok.split(':');
        let cands: Vec<usize> = it.next().unwrap().split('/').map(|s| s.parse().unwrap()).collect();
        let face: Option<usize> = it.next().map(|s| s.parse().unwrap());
        let h = hs.last().unwrap();
        // el primer pliegue de la lista que siga plegado y cuya recta deje la cara a un lado
        let c0 = cands
            .iter()
            .copied()
            .find(|&c| h.asg[c].is_fold() && undo_reflect(&ctx, h, c, face).is_ok())
            .unwrap_or(cands[0]);
        match undo_reflect(&ctx, h, c0, face) {
            Ok((asg, x, exp)) => {
                let nx = x.iter().filter(|b| **b).count();
                match realize_undo(&ctx, &format!("sin_{c0}"), asg, &x, &exp, 4096, &h.st.maps) {
                    Ok((nh, flipped, tries)) => {
                        println!(
                            "deshacer recta de {c0}: X {nx} caras {:?}; volteados {:?} ({tries} intentos); quedan {} plegados; pila {} figura {} nodos/{} tri; orden distinto del esperado {} (impuesto {}); {:.0} ms",
                            (0..x.len()).filter(|&f| x[f]).collect::<Vec<_>>(),
                            flipped,
                            nh.folded().len(),
                            nh.fig.stats.max_stack,
                            nh.fig.nodes.len(),
                            nh.fig.triangles.len(),
                            nh.order_disagree,
                            nh.order_imposed,
                            nh.ms
                        );
                        hs.push(nh);
                    }
                    Err(e) => {
                        println!("deshacer recta de {c0}: X {nx} caras -> NO REALIZA: {e}");
                        break;
                    }
                }
            }
            Err(e) => {
                println!("deshacer recta de {c0}: {e}");
                break;
            }
        }
    }
    let last = hs.last().unwrap();
    println!("ultimo hito: {} plegados {:?}", last.folded().len(), last.folded());
    print_sided(&ctx, last);
    if let Some(out) = out_dir() {
        let mut panels = Vec::new();
        for h in &hs {
            panels.push(ctx.cp_panel(&h.st, &[], &[], true));
        }
        draw_panels(&format!("{out}/hitos_plegados.png"), &panels, hs.len().min(6), 300);
        draw_labeled(&format!("{out}/hito_ultimo_cp.png"), &ctx, &last.asg, 1500);
    }
}

fn crane() -> (CreasePattern, Ctx) {
    let path = std::env::var("CRANE").unwrap_or(CRANE_DEFAULT.into());
    let text = std::fs::read_to_string(&path).unwrap();
    let cp = formats::fold::from_fold(&text).unwrap().cp;
    let ctx = prepare("crane", &cp).unwrap();
    (cp, ctx)
}

/// Inventario: el patrón convexificado de la grulla, sus pliegues y las rectas del atasco.
#[test]
#[ignore = "spike F4-T1e: inventario"]
fn etapas_inventario() {
    let (cp, ctx) = crane();
    println!(
        "original {}v/{}c/{}f; convexificado {}v/{}c/{}f; D {:.4}; grosor {:.3e}",
        cp.vertices.len(),
        cp.creases.len(),
        cp.faces.len(),
        ctx.cpc.vertices.len(),
        ctx.cpc.creases.len(),
        ctx.cpc.faces.len(),
        ctx.d,
        ctx.thickness
    );
    for (i, c) in ctx.cpc.creases.iter().enumerate() {
        let (a, b) = (ctx.cpc.vertices[c.v0].position, ctx.cpc.vertices[c.v1].position);
        println!(
            "c{i:>3} {} v{}({:.4},{:.4}) - v{}({:.4},{:.4}) caras {:?} plegado {}",
            short(c.assignment),
            c.v0,
            a.x,
            a.y,
            c.v1,
            b.x,
            b.y,
            ctx.topo.crease_faces[i],
            ctx.is_folded(&ctx.final_state, i)
        );
    }
    let (steps, real, stuck) = decompose(&ctx, true);
    let st = steps.last().map(|s| s.state_after.clone()).unwrap_or(ctx.final_state.clone());
    let _ = real;
    if let Some(blocks) = stuck {
        for b in &blocks {
            let sided: Vec<String> =
                b.sided.iter().map(|(s, f)| format!("lado{s}:{}caras{:?}", f.len(), f)).collect();
            println!(
                "recta n=({:.3},{:.3}) o={:.4} pliegues {:?} +{} -{} caballo {} bloquean {:?} {}",
                b.n[0],
                b.n[1],
                b.o,
                b.creases,
                b.comps_pos,
                b.comps_neg,
                b.comps_straddle,
                b.blockers,
                sided.join(" ")
            );
        }
    }
    let rem: BTreeSet<usize> = ctx.folded(&st).into_iter().collect();
    println!("plegados tras el ala: {} {:?}", rem.len(), rem);
    if let Ok(out) = std::env::var("OUT") {
        let asg: Vec<CreaseAssignment> = ctx.cpc.creases.iter().map(|c| c.assignment).collect();
        draw_labeled(&format!("{out}/crane_cp_indices.png"), &ctx, &asg, 1500);
    }
}

/// Segmentos de un dígito en «7 segmentos» (caja 0..1 × 0..2, y hacia abajo).
fn digit_segs(d: u8) -> Vec<((f64, f64), (f64, f64))> {
    let s = [
        ((0.0, 0.0), (1.0, 0.0)), // a arriba
        ((1.0, 0.0), (1.0, 1.0)), // b
        ((1.0, 1.0), (1.0, 2.0)), // c
        ((0.0, 2.0), (1.0, 2.0)), // d abajo
        ((0.0, 1.0), (0.0, 2.0)), // e
        ((0.0, 0.0), (0.0, 1.0)), // f
        ((0.0, 1.0), (1.0, 1.0)), // g
    ];
    let on: &[usize] = match d {
        0 => &[0, 1, 2, 3, 4, 5],
        1 => &[1, 2],
        2 => &[0, 1, 6, 4, 3],
        3 => &[0, 1, 6, 2, 3],
        4 => &[5, 6, 1, 2],
        5 => &[0, 5, 6, 2, 3],
        6 => &[0, 5, 6, 4, 2, 3],
        7 => &[0, 1, 2],
        8 => &[0, 1, 2, 3, 4, 5, 6],
        _ => &[0, 1, 2, 3, 5, 6],
    };
    on.iter().map(|&i| s[i]).collect()
}

/// El patrón en papel, grande, con el índice de cada pliegue en su punto medio (M rojo, V azul,
/// F gris claro, borde negro).
pub fn draw_labeled(path: &str, ctx: &Ctx, asg: &[CreaseAssignment], size: u32) {
    use tiny_skia::{Color, Paint, PathBuilder, Pixmap, Stroke, Transform};
    let mut pm = Pixmap::new(size, size).unwrap();
    pm.fill(Color::WHITE);
    let s = (size as f64 - 40.0) / 1.0;
    let tr = |x: f64, y: f64| (20.0 + (x * s) as f32, size as f32 - 20.0 - (y * s) as f32);
    let mut paint = Paint::default();
    paint.anti_alias = true;
    let line = |pm: &mut Pixmap, a: (f32, f32), b: (f32, f32), c: [u8; 4], w: f32, paint: &mut Paint| {
        let mut pb = PathBuilder::new();
        pb.move_to(a.0, a.1);
        pb.line_to(b.0, b.1);
        if let Some(p) = pb.finish() {
            paint.set_color_rgba8(c[0], c[1], c[2], c[3]);
            pm.stroke_path(&p, paint, &Stroke { width: w, ..Stroke::default() }, Transform::identity(), None);
        }
    };
    for (i, c) in ctx.cpc.creases.iter().enumerate() {
        let (a, b) = (ctx.cpc.vertices[c.v0].position, ctx.cpc.vertices[c.v1].position);
        let col = match asg[i] {
            CreaseAssignment::Mountain => [220, 0, 0, 255],
            CreaseAssignment::Valley => [0, 0, 230, 255],
            CreaseAssignment::Border => [0, 0, 0, 255],
            _ => [200, 200, 200, 255],
        };
        line(&mut pm, tr(a.x, a.y), tr(b.x, b.y), col, 2.0, &mut paint);
        if asg[i] == CreaseAssignment::Border {
            continue;
        }
        let m = tr(0.5 * (a.x + b.x), 0.5 * (a.y + b.y));
        let txt = format!("{i}");
        let (w, h) = (5.0f32, 5.0f32);
        let x0 = m.0 - (txt.len() as f32) * (w + 3.0) * 0.5;
        for (k, ch) in txt.bytes().enumerate() {
            for ((x1, y1), (x2, y2)) in digit_segs(ch - b'0') {
                let ox = x0 + k as f32 * (w + 3.0);
                let oy = m.1 - h;
                line(
                    &mut pm,
                    (ox + x1 as f32 * w, oy + y1 as f32 * h),
                    (ox + x2 as f32 * w, oy + y2 as f32 * h),
                    [0, 120, 0, 255],
                    1.4,
                    &mut paint,
                );
            }
        }
    }
    pm.save_png(path).unwrap();
}

// ================================================================== cadena y pista

/// Deshace una recta (ver `etapas_hitos`): el primer pliegue de `cands` aún plegado cuya recta
/// deja la componente `face` (o la menor) a un lado.
fn undo_step(ctx: &Ctx, h: &Hito, cands: &[usize], face: Option<usize>, name: &str) -> Result<(Hito, String), String> {
    let c0 = cands
        .iter()
        .copied()
        .find(|&c| h.asg[c].is_fold() && undo_reflect(ctx, h, c, face).is_ok())
        .ok_or(format!("{name}: ninguna recta de {cands:?} deja la cara {face:?} a un lado"))?;
    let (asg, x, exp) = undo_reflect(ctx, h, c0, face)?;
    let (nh, flipped, tries) = realize_undo(ctx, name, asg, &x, &exp, 4096, &h.st.maps)?;
    let xs: Vec<usize> = (0..x.len()).filter(|&f| x[f]).collect();
    let desc = format!(
        "{name}: recta de {c0}, X {} caras {:?}, volteados {:?} ({tries} intentos), quedan {} plegados, pila {}, figura {} nodos/{} tri, orden resto-resto cambiado por el resolvedor {} (impuesto {}), {:.0} ms",
        xs.len(),
        xs,
        flipped,
        nh.folded().len(),
        nh.fig.stats.max_stack,
        nh.fig.nodes.len(),
        nh.fig.triangles.len(),
        nh.order_disagree,
        nh.order_imposed,
        nh.ms
    );
    Ok((nh, desc))
}

/// La cadena A MANO de la grulla (fase A): índices 0 = papel ... 9 = grulla. La elección de
/// QUÉ recta deshacer en cada paso es humana (conocimiento de la grulla); la reescritura del
/// estado (reflexión + búsqueda de volteos M/V + capas) es genérica.
fn crane_chain(ctx: &Ctx, log: &mut Vec<String>) -> Vec<Hito> {
    let l1: Vec<usize> = vec![2, 3, 5, 20, 42, 43, 44, 45, 48, 49, 53, 54, 76, 77];
    let l2: Vec<usize> = vec![10, 13, 28, 30, 56, 57, 64, 65, 80, 86, 90, 99, 100, 105, 106, 109, 110, 113];
    let steps: Vec<(&str, Vec<usize>, Option<usize>)> = vec![
        ("sin el ala", vec![59], None),
        ("sin la cabeza", vec![91], None),
        ("sin el cuello", vec![17], None),
        ("sin la cola", vec![19], None),
        ("estrechado 1", l1.clone(), Some(6)),
        ("estrechado 2", l1, Some(0)),
        ("estrechado 3", l2.clone(), Some(16)),
        ("estrechado 4 = base pájaro", l2, Some(10)),
    ];
    let asg0: Vec<CreaseAssignment> = ctx.cpc.creases.iter().map(|c| c.assignment).collect();
    let mut chain = vec![realize_hito(ctx, "grulla", asg0, None).expect("grulla")];
    for (name, cands, face) in steps {
        let (h, d) = undo_step(ctx, chain.last().unwrap(), &cands, face, name).expect(name);
        log.push(d);
        chain.push(h);
    }
    let flat: Vec<CreaseAssignment> = ctx
        .cpc
        .creases
        .iter()
        .map(|c| if c.assignment == CreaseAssignment::Border { c.assignment } else { CreaseAssignment::Flat })
        .collect();
    match realize_hito(ctx, "papel", flat, None) {
        Ok(h) => chain.push(h),
        Err(e) => panic!("papel: {e}"),
    }
    chain.reverse();
    chain
}

struct TramoOut {
    label: String,
    mesh: tramo::TMesh,
    frames: Vec<tramo::Frame>,
    pen: Vec<Vec<usize>>,
    line: String,
    ok: bool,
}

fn face_center(ctx: &Ctx, f: usize) -> (f64, f64) {
    let vs = &ctx.cpc.faces[f].vertices;
    let c = vs.iter().fold(nalgebra::Vector2::zeros(), |a, &v| a + ctx.cpc.vertices[v].position.coords) / vs.len() as f64;
    (c.x, c.y)
}

/// Calendario interno del tramo (opción a), por variable de entorno `CAL_<k>`:
/// `"c1/c2/...=s0:s1:open;..."` para los pliegues dados.
fn apply_cal(m: &mut tramo::TMesh, spec: &str) {
    for part in spec.split(';').filter(|s| !s.is_empty()) {
        let (cs, v) = part.split_once('=').unwrap();
        let nums: Vec<f64> = v.split(':').map(|s| s.parse().unwrap()).collect();
        let set: BTreeSet<usize> = cs.split('/').map(|s| s.parse().unwrap()).collect();
        for h in m.hinges.iter_mut() {
            if let Some(c) = h.crease {
                if set.contains(&c) {
                    h.cal = tramo::Cal { s0: nums[0], s1: nums[1], open: nums.get(2).copied().unwrap_or(0.0) };
                }
            }
        }
    }
}

/// Guía rígida del pliegue simple de la recta del pliegue `c0` en el hito `hi`: el grupo X (la
/// componente menor a un lado) gira alrededor de la recta, por encima si X está encima del resto.
fn make_guide(ctx: &Ctx, hi: &Hito, mesh: &tramo::TMesh, c0: usize) -> Option<tramo::Guide> {
    let (_, x, _) = undo_reflect(ctx, hi, c0, None).ok()?;
    let lc = line_comps(ctx, &hi.st, c0)?;
    let nn = mesh.paper.len();
    let mut faces: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); nn];
    for (t, tri) in mesh.tris.iter().enumerate() {
        for &v in tri {
            faces[v].insert(mesh.tri_face[t]);
        }
    }
    let xnode: Vec<bool> = faces.iter().map(|fs| !fs.is_empty() && fs.iter().all(|&f| x[f])).collect();
    let hinge: Vec<usize> = (0..nn).filter(|&i| faces[i].iter().any(|&f| x[f]) && faces[i].iter().any(|&f| !x[f])).collect();
    let za = hinge.iter().map(|&i| mesh.x_hi[i].z).sum::<f64>() / hinge.len().max(1) as f64;
    let n = tramo::V3::new(lc.n[0], lc.n[1], 0.0);
    let p = n * (lc.o / ctx.d) + tramo::V3::new(0.0, 0.0, za);
    let u = tramo::V3::new(-lc.n[1], lc.n[0], 0.0);
    // ¿X encima del resto donde se solapan?
    let (mut up, mut down) = (0, 0);
    for (k, v) in &hi.st.order {
        let (a, b) = engine::flat_layers::math::unpair_key(*k);
        let (a, b) = (a as usize, b as usize);
        if x[a] != x[b] {
            let a_above = *v;
            if x[a] == a_above { up += 1 } else { down += 1 }
        }
    }
    let mut g = tramo::Guide { xnode, p, u, sign: 1.0 };
    let zc = |g: &tramo::Guide| {
        let r = g.rotate(&mesh.x_hi, std::f64::consts::FRAC_PI_2);
        let xs: Vec<f64> = (0..nn).filter(|&i| g.xnode[i]).map(|i| r[i].z).collect();
        xs.iter().sum::<f64>() / xs.len().max(1) as f64
    };
    let want_up = up >= down;
    if (zc(&g) > za) != want_up {
        g.sign = -1.0;
    }
    println!("   guía: X {} caras, encima {up} debajo {down}, eje z {za:.4}", x.iter().filter(|b| **b).count());
    Some(g)
}

fn run_tramo(ctx: &Ctx, hi: &Hito, lo: &Hito, label: &str, cal: Option<String>, p: tramo::Params) -> TramoOut {
    use tramo::*;
    let tb = std::time::Instant::now();
    let mut mesh = build_tmesh(ctx, hi, lo);
    // grupo que se mueve: caras cuyo mapa al plano cambia entre los dos hitos (el resto, quieto)
    let moving: Vec<bool> = {
        let same: Vec<bool> = (0..ctx.cpc.faces.len())
            .map(|f| {
                let (a, b) = (hi.st.maps[f], lo.st.maps[f]);
                (0..2).all(|i| (0..2).all(|j| (a.m[i][j] - b.m[i][j]).abs() < 1e-9) && (a.t[i] - b.t[i]).abs() < 1e-9 * ctx.d)
            })
            .collect();
        // F4-T1f: QUIETO = mismo mapa en los dos hitos, SIEMPRE (antes, si menos de la mitad
        // de las caras conservaba el mapa, se invertía la etiqueta: en el estrechado x4 y en el
        // colapso «resto» eran caras que SÍ se mueven). MOVE_MAJ=1 restaura lo anterior.
        let nsame = same.iter().filter(|b| **b).count();
        if std::env::var("MOVE_MAJ").is_ok() {
            same.iter().map(|&s| if 2 * nsame >= same.len() { !s } else { s }).collect()
        } else {
            // las caras se agrupan por su movimiento RELATIVO C_f = lo_f ∘ hi_f⁻¹; el grupo de
            // más área es lo QUIETO. Si su C no es la identidad (el marco del hito ancla una cara
            // que se mueve), x_lo se re-expresa en el marco de lo quieto: C⁻¹ en el plano y, si C
            // invierte (det < 0), z -> c − z (giro de π alrededor de la recta: movimiento propio)
            let nf = ctx.cpc.faces.len();
            let cs: Vec<Aff> = (0..nf).map(|f| lo.st.maps[f].compose(&hi.st.maps[f].inverse())).collect();
            let q = |v: f64| (v * 1e6).round() as i64;
            let key = |a: &Aff| [q(a.m[0][0]), q(a.m[0][1]), q(a.m[1][0]), q(a.m[1][1]), q(a.t[0] / ctx.d), q(a.t[1] / ctx.d)];
            let mut groups: std::collections::BTreeMap<[i64; 6], (f64, Vec<usize>)> = Default::default();
            for f in 0..nf {
                let e = groups.entry(key(&cs[f])).or_insert((0.0, Vec::new()));
                e.0 += face_area(&ctx.cpc, f);
                e.1.push(f);
            }
            let (_, (_, gf)) = groups.iter().max_by(|a, b| a.1 .0.total_cmp(&b.1 .0)).unwrap();
            let mv: Vec<bool> = (0..nf).map(|f| !gf.contains(&f)).collect();
            let c = cs[gf[0]];
            let ident = key(&c) == key(&Aff { m: [[1.0, 0.0], [0.0, 1.0]], t: [0.0, 0.0] });
            if !ident {
                let ci = c.inverse();
                let mut gn = vec![true; mesh.paper.len()];
                for (t, tri) in mesh.tris.iter().enumerate() {
                    if mv[mesh.tri_face[t]] {
                        for &v in tri {
                            gn[v] = false;
                        }
                    }
                }
                let flip = c.det() < 0.0;
                let sel: Vec<usize> = (0..gn.len()).filter(|&i| gn[i]).collect();
                let cz = sel.iter().map(|&i| mesh.x_hi[i].z + mesh.x_lo[i].z).sum::<f64>() / sel.len().max(1) as f64;
                for x in mesh.x_lo.iter_mut() {
                    let pp = ci.apply(nalgebra::Point2::new(x.x * ctx.d, x.y * ctx.d));
                    *x = tramo::V3::new(pp.x / ctx.d, pp.y / ctx.d, if flip { cz - x.z } else { x.z });
                }
                println!("   {label}: lo quieto ({} caras de {nf}) se mueve en el marco del hito (det {:+.0}): x_lo re-expresado en su marco", gf.len(), c.det());
            }
            mv
        }
    };
    // HOLGURA (OPEN=fracción): los pliegues plegados en los dos hitos que tocan una cara que se
    // solapa con el grupo se abren un poco en vuelo (bump sin(πs)) y se vuelven a cerrar
    if let Ok(o) = std::env::var("OPEN") {
        let amt: f64 = o.parse().unwrap();
        let mut near = vec![false; ctx.cpc.faces.len()];
        for k in hi.st.order.keys() {
            let (a, b) = engine::flat_layers::math::unpair_key(*k);
            let (a, b) = (a as usize, b as usize);
            if moving[a] != moving[b] {
                near[if moving[a] { b } else { a }] = true;
            }
        }
        let mut nopen = 0;
        for h in mesh.hinges.iter_mut() {
            if let Some(c) = h.crease {
                let fs = &ctx.topo.crease_faces[c];
                if hi.asg[c].is_fold() && lo.asg[c].is_fold() && fs.iter().any(|&f| near[f] && !moving[f]) {
                    h.cal.open = amt;
                    nopen += 1;
                }
            }
        }
        println!("   {label}: holgura {amt} en {nopen} bisagras de pliegues que envuelven al grupo");
    }
    if let Some(c) = &cal {
        apply_cal(&mut mesh, c);
    }
    let build_s = tb.elapsed().as_secs_f64();
    let pen_hi = pen_pairs(&mesh.tris, &p3(&mesh.x_hi)).len();
    let pen_lo = pen_pairs(&mesh.tris, &p3(&mesh.x_lo)).len();
    let changed: Vec<usize> = (0..ctx.cpc.creases.len()).filter(|&c| hi.asg[c] != lo.asg[c]).collect();
    let mut p = p;
    if let Some(it) = std::env::var(format!("ITERS_{}", label.split_whitespace().next().unwrap_or(""))).ok().and_then(|v| v.parse().ok()) {
        p.iters = it;
    }
    // F4-T1f: nodos QUIETOS (todas sus caras quietas) y su informe entre hitos
    let tau = ctx.thickness / ctx.d;
    let qn: Vec<bool> = {
        let mut fs: Vec<Vec<usize>> = vec![Vec::new(); mesh.paper.len()];
        for (t, tri) in mesh.tris.iter().enumerate() {
            for &v in tri {
                fs[v].push(mesh.tri_face[t]);
            }
        }
        fs.iter().map(|f| !f.is_empty() && f.iter().all(|&f| !moving[f])).collect()
    };
    let qidx: Vec<usize> = (0..qn.len()).filter(|&i| qn[i]).collect();
    println!("   {label}: {}", quiet_report(&mesh, &moving, &qn, tau));
    // ANILLO de cada cara: distancia (en caras vecinas por un pliegue) al grupo que se mueve;
    // 0 = se mueve, 1 = toca al grupo por un pliegue (la «solapa» que lo envuelve), ...
    let nf = ctx.cpc.faces.len();
    let ring: Vec<usize> = {
        let mut r = vec![usize::MAX; nf];
        let mut q = std::collections::VecDeque::new();
        for f in 0..nf {
            if moving[f] {
                r[f] = 0;
                q.push_back(f);
            }
        }
        while let Some(f) = q.pop_front() {
            for &c in &ctx.topo.face_creases[f] {
                for &g in &ctx.topo.crease_faces[c] {
                    if r[g] == usize::MAX {
                        r[g] = r[f] + 1;
                        q.push_back(g);
                    }
                }
            }
        }
        r
    };
    // PIN=k: la parte quieta sigue la interpolación lineal entre hitos (resorte de rigidez k);
    // PIN_RING=r deja SUELTAS las caras quietas de anillo ≤ r (la solapa que envuelve al grupo)
    let tk = label.split_whitespace().next().unwrap_or("");
    let envk = |name: &str| std::env::var(format!("{name}_{tk}")).or_else(|_| std::env::var(name)).ok();
    if let Some(k) = envk("PIN").and_then(|v| v.parse::<f64>().ok()).filter(|k| *k > 0.0) {
        let rmax: usize = envk("PIN_RING").and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut pin = qn.clone();
        // PIN_HINGE=1: también los nodos de la BISAGRA (caras quietas y móviles a la vez); solo
        // tiene sentido en un pliegue simple (el eje no se mueve)
        if envk("PIN_HINGE").as_deref() == Some("1") {
            let mut fs: Vec<(bool, bool)> = vec![(false, false); qn.len()];
            for (t, tri) in mesh.tris.iter().enumerate() {
                for &v in tri {
                    if moving[mesh.tri_face[t]] {
                        fs[v].0 = true;
                    } else {
                        fs[v].1 = true;
                    }
                }
            }
            // PIN_HINGE_K=k': la bisagra atada con un resorte BLANDO k' en vez del rígido
            let hk = envk("PIN_HINGE_K").and_then(|v| v.parse::<f64>().ok());
            let hn: Vec<usize> = (0..qn.len()).filter(|&i| fs[i].0 && fs[i].1).collect();
            if let Some(hk) = hk {
                p.pin_soft = vec![false; qn.len()];
                for &i in &hn {
                    p.pin_soft[i] = true;
                }
                p.pin_ksoft = hk;
            } else {
                for &i in &hn {
                    pin[i] = true;
                }
            }
            println!("   {label}: PIN_HINGE: {} nodos de bisagra atados{}", hn.len(), hk.map(|k| format!(" con resorte blando {k:e}")).unwrap_or_default());
        }
        for (t, tri) in mesh.tris.iter().enumerate() {
            let r = ring[mesh.tri_face[t]];
            if r >= 1 && r <= rmax {
                for &v in tri {
                    pin[v] = false;
                }
            }
        }
        println!("   {label}: PIN k={k:e}, sueltas las caras de anillo ≤ {rmax}: {} nodos atados de {} quietos", pin.iter().filter(|b| **b).count(), qidx.len());
        // PIN_SOFT=k': las caras quietas sueltas (anillo ≤ r) atadas con un resorte BLANDO
        if let Some(ks) = envk("PIN_SOFT").and_then(|v| v.parse::<f64>().ok()) {
            p.pin_soft = (0..qn.len()).map(|i| qn[i] && !pin[i]).collect();
            p.pin_ksoft = ks;
            println!("   {label}: PIN_SOFT k'={ks:e} en {} nodos", p.pin_soft.iter().filter(|b| **b).count());
        }
        p.pin = pin;
        p.pin_k = k;
        p.pin_lin = std::env::var("PIN_W").map(|v| v == "lin").unwrap_or(false);
        // ENV=R: guía de PLIEGUE INVERTIDO. Solapa envolvente = caras quietas de anillo 1..R; su
        // mitad de arriba / abajo (por el orden con el grupo en el hito, o por z si no se solapan);
        // lomo = recta ajustada a los pliegues plegados entre una cara de arriba y una de abajo.
        // Las dos mitades giran ±ENV_PHI·b(s) alrededor del lomo (abrir, pasar, cerrar); los
        // pliegues que cambian pasan en s ∈ [a, 1−a] (ENV_A = a); la solapa va atada a esa
        // trayectoria con ENV_K y es el predictor de cada fotograma.
        if let Some(rr) = envk("ENV").and_then(|v| v.parse::<usize>().ok()) {
            let phi: f64 = envk("ENV_PHI").and_then(|v| v.parse().ok()).unwrap_or(0.3);
            let a: f64 = envk("ENV_A").and_then(|v| v.parse().ok()).unwrap_or(0.25);
            let ek: f64 = envk("ENV_K").and_then(|v| v.parse().ok()).unwrap_or(1e6);
            let nfc = ctx.cpc.faces.len();
            let ef: Vec<bool> = (0..nfc).map(|f| !moving[f] && ring[f] >= 1 && ring[f] <= rr).collect();
            // z medio de cada cara y del grupo en el hito hi
            let mut zf = vec![(0.0f64, 0usize); nfc];
            for (t, tri) in mesh.tris.iter().enumerate() {
                for &v in tri {
                    let e = &mut zf[mesh.tri_face[t]];
                    e.0 += mesh.x_hi[v].z;
                    e.1 += 1;
                }
            }
            let zx = {
                let (s, n) = (0..nfc).filter(|&f| moving[f]).fold((0.0, 0), |acc, f| (acc.0 + zf[f].0, acc.1 + zf[f].1));
                s / n.max(1) as f64
            };
            let mut vote = vec![0i64; nfc];
            for (kk, v) in &hi.st.order {
                let (fa, fb) = engine::flat_layers::math::unpair_key(*kk);
                let (fa, fb) = (fa as usize, fb as usize);
                // `v` = «fa encima de fb»
                if ef[fa] && moving[fb] {
                    vote[fa] += if *v { 1 } else { -1 };
                } else if ef[fb] && moving[fa] {
                    vote[fb] += if *v { -1 } else { 1 };
                }
            }
            let side_f: Vec<i8> = (0..nfc)
                .map(|f| {
                    if !ef[f] {
                        0
                    } else if vote[f] != 0 {
                        vote[f].signum() as i8
                    } else if zf[f].0 / zf[f].1.max(1) as f64 >= zx {
                        1
                    } else {
                        -1
                    }
                })
                .collect();
            // lomo: pliegues plegados en hi entre una cara de arriba y una de abajo de la solapa
            let pos = ctx.positions(&hi.st);
            let mut pts: Vec<nalgebra::Point2<f64>> = Vec::new();
            let mut spine_c = Vec::new();
            for (c, fs) in ctx.topo.crease_faces.iter().enumerate() {
                if fs.len() == 2 && hi.asg[c].is_fold() && side_f[fs[0]] * side_f[fs[1]] == -1 {
                    let cr = &ctx.cpc.creases[c];
                    pts.push(pos[cr.v0] / ctx.d);
                    pts.push(pos[cr.v1] / ctx.d);
                    spine_c.push(c);
                }
            }
            if pts.len() >= 2 {
                let cen = pts.iter().fold(nalgebra::Vector2::zeros(), |acc, q| acc + q.coords) / pts.len() as f64;
                let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
                for q in &pts {
                    let d = q.coords - cen;
                    sxx += d.x * d.x;
                    sxy += d.x * d.y;
                    syy += d.y * d.y;
                }
                let ang = 0.5 * (2.0 * sxy).atan2(sxx - syy);
                let u = tramo::V3::new(ang.cos(), ang.sin(), 0.0);
                let off = pts.iter().map(|q| { let d = q.coords - cen; (d.x * u.y - d.y * u.x).abs() }).fold(0.0, f64::max);
                let pp = tramo::V3::new(cen.x, cen.y, zx);
                // nodos: todas sus caras en la solapa y del mismo lado
                let mut nside = vec![0i8; mesh.paper.len()];
                let mut mixed = vec![false; mesh.paper.len()];
                for (t, tri) in mesh.tris.iter().enumerate() {
                    let sf = side_f[mesh.tri_face[t]];
                    for &v in tri {
                        if sf == 0 || (nside[v] != 0 && nside[v] != sf) {
                            mixed[v] = true;
                        } else {
                            nside[v] = sf;
                        }
                    }
                }
                for i in 0..nside.len() {
                    if mixed[i] {
                        nside[i] = 0;
                    }
                }
                // signo: la mitad de arriba sube
                let up: Vec<usize> = (0..nside.len()).filter(|&i| nside[i] == 1).collect();
                let zc = |phi: f64| {
                    up.iter()
                        .map(|&i| {
                            let v = mesh.x_hi[i] - pp;
                            let (c, s) = (phi.cos(), phi.sin());
                            (pp + v * c + u.cross(&v) * s + u * (u.dot(&v) * (1.0 - c))).z
                        })
                        .sum::<f64>()
                };
                let sign = if zc(0.1) >= zc(0.0) { 1.0 } else { -1.0 };
                let mut pin = std::mem::take(&mut p.pin);
                let mut soft = if p.pin_soft.is_empty() { vec![false; nside.len()] } else { std::mem::take(&mut p.pin_soft) };
                for i in 0..nside.len() {
                    if nside[i] != 0 {
                        pin[i] = false;
                        soft[i] = true;
                    }
                }
                p.pin = pin;
                p.pin_soft = soft;
                p.pin_ksoft = ek;
                // ENV_DECAY=1: el giro decae con el anillo (anillo 1 entero, anillo R = 1/R): la
                // solapa se abre junto al grupo y se dobla hacia lo atado, en vez de girar rígida
                let decay = envk("ENV_DECAY").as_deref() == Some("1");
                let mut nring = vec![usize::MAX; nside.len()];
                for (t, tri) in mesh.tris.iter().enumerate() {
                    for &v in tri {
                        nring[v] = nring[v].min(ring[mesh.tri_face[t]]);
                    }
                }
                p.env_side = (0..nside.len())
                    .map(|i| {
                        let w = if decay && nring[i] >= 1 { 1.0 - (nring[i] - 1) as f64 / rr as f64 } else { 1.0 };
                        f64::from(nside[i]) * sign * w
                    })
                    .collect();
                p.env_p = pp;
                p.env_u = u;
                p.env_phi = phi;
                p.env_a = a;
                for h in mesh.hinges.iter_mut() {
                    if let Some(c) = h.crease {
                        if hi.asg[c] != lo.asg[c] {
                            h.cal = tramo::Cal { s0: a, s1: 1.0 - a, open: 0.0 };
                        }
                    }
                }
                println!(
                    "   {label}: GUÍA INVERTIDO anillo ≤ {rr}: solapa {} caras (arriba {} abajo {}), {} nodos girando ({} arriba), lomo {} pliegues {:?} (dispersión {:.1} τ), φ {phi} rad, a {a}, k {ek:e}",
                    ef.iter().filter(|b| **b).count(),
                    side_f.iter().filter(|&&s| s == 1).count(),
                    side_f.iter().filter(|&&s| s == -1).count(),
                    nside.iter().filter(|&&s| s != 0).count(),
                    up.len(),
                    spine_c.len(),
                    spine_c,
                    off / tau
                );
            } else {
                println!("   {label}: GUÍA INVERTIDO: sin lomo (ningún pliegue plegado entre las dos mitades)");
            }
        }
    }
    // CON=k: contacto de barrera limitado a pares de triángulos QUIETOS separados ≥ τ y con el
    // mismo orden en los dos hitos (la interpolación nunca los cruza); al menos un nodo suelto.
    if let Some(ck) = envk("CON").and_then(|v| v.parse::<f64>().ok()).filter(|k| *k > 0.0) {
        let tc = std::time::Instant::now();
        let delta: f64 = envk("CON_DELTA").and_then(|v| v.parse().ok()).unwrap_or(0.5) * tau;
        let free = |i: usize| !p.pin.get(i).copied().unwrap_or(false);
        let qt: Vec<usize> = (0..mesh.tris.len()).filter(|&t| !moving[mesh.tri_face[t]]).collect();
        let bb: Vec<[f64; 4]> = mesh
            .tris
            .iter()
            .map(|t| {
                let xs = t.map(|v| mesh.x_hi[v]);
                [xs.iter().map(|q| q.x).fold(f64::MAX, f64::min), xs.iter().map(|q| q.x).fold(f64::MIN, f64::max), xs.iter().map(|q| q.y).fold(f64::MAX, f64::min), xs.iter().map(|q| q.y).fold(f64::MIN, f64::max)]
            })
            .collect();
        let mut con = Vec::new();
        let mut npairs = 0usize;
        for (ii, &a) in qt.iter().enumerate() {
            for &b in &qt[ii + 1..] {
                let (ba, bbx) = (bb[a], bb[b]);
                if ba[1] < bbx[0] || bbx[1] < ba[0] || ba[3] < bbx[2] || bbx[3] < ba[2] {
                    continue;
                }
                let (ta, tb) = (mesh.tris[a], mesh.tris[b]);
                if ta.iter().any(|v| tb.contains(v)) || !(ta.iter().chain(&tb).any(|&v| free(v))) {
                    continue;
                }
                if quiet_pair_class(&mesh, a, b, tau) != 2 {
                    continue;
                }
                let Some(g) = pair_gap(&mesh, &mesh.x_hi, a, b) else { continue };
                // b encima de a si el hueco z_b − z_a es positivo
                let b_above = g.0 > 0.0;
                let side = |t: [usize; 3], other: [usize; 3]| {
                    let (x0, x1, x2) = (mesh.x_hi[t[0]], mesh.x_hi[t[1]], mesh.x_hi[t[2]]);
                    let n = (x1 - x0).cross(&(x2 - x0));
                    let c = (mesh.x_hi[other[0]] + mesh.x_hi[other[1]] + mesh.x_hi[other[2]]) / 3.0;
                    if n.dot(&(c - x0)) >= 0.0 { 1.0 } else { -1.0 }
                };
                let _ = b_above;
                let (sa, sb) = (side(ta, tb), side(tb, ta));
                for &v in &tb {
                    con.push((v, ta, sa));
                }
                for &v in &ta {
                    con.push((v, tb, sb));
                }
                npairs += 1;
            }
        }
        println!("   {label}: CONTACTO de barrera: {npairs} pares de orden conocido, {} restricciones vértice-triángulo, k {ck:e}, δ {:.2} τ ({:.2} s)", con.len(), delta / tau, tc.elapsed().as_secs_f64());
        p.con = con;
        p.con_k = ck;
        p.con_delta = delta;
    }
    let model = Model { m: &mesh, p: p.clone() };
    let cur0 = initial_cur(&mesh, &mesh.x_hi);
    let guide = std::env::var(format!("RIGID_{}", label.split_whitespace().next().unwrap_or(""))).ok().and_then(|c| make_guide(ctx, hi, &mesh, c.parse().ok()?));
    if let Some(g) = &guide {
        println!("   {label}: guía rígida, {} nodos giran, signo {}", g.xnode.iter().filter(|b| **b).count(), g.sign);
    }
    let (frames, st) = march_guided(&model, mesh.x_hi.clone(), cur0, 1.0, 0.0, guide.as_ref());
    let end = &frames.last().unwrap().x;
    let rms = rms_aligned(end, &mesh.x_lo);
    let (sg_ok, sg_n, sg_bad) = signs_at(&mesh, end, lo);
    let sg_hito = signs_at(&mesh, &mesh.x_lo, lo).2;
    let sg_ok_rel = sg_bad.iter().all(|c| sg_hito.contains(c));
    // medidas por fotograma
    let tm = std::time::Instant::now();
    let mut disps = Vec::new();
    let (mut dmax, mut dmax_s) = (0.0f64, 0.0);
    for k in 1..frames.len() {
        let d = frames[k].x.iter().zip(&frames[k - 1].x).map(|(a, b)| (a - b).norm()).fold(0.0, f64::max);
        disps.push(d);
        if d > dmax {
            dmax = d;
            dmax_s = frames[k].s;
        }
    }
    let mut ds = disps.clone();
    ds.sort_by(|a, b| a.total_cmp(b));
    let dp99 = if ds.is_empty() { 0.0 } else { ds[((ds.len() as f64 * 0.99) as usize).min(ds.len() - 1)] };
    let (mut smax, mut smax_s, mut smax_at, mut sp99, mut sp99_s) = (0.0f64, 0.0, (0.0, 0.0), 0.0f64, 0.0);
    let mut pen: Vec<Vec<usize>> = Vec::new();
    let (mut pen_peak, mut pen_peak_s, mut pen_frames) = (0usize, 0.0, 0usize);
    let (mut deep_peak, mut deep_peak_s, mut deep_frames) = (0usize, 0.0, 0usize);
    let (mut mot_max, mut mot_p99) = (0.0f64, 0.0f64);
    let mut cls = [0usize; 3];
    // F4-T1f: desvío de lo quieto respecto de la interpolación lineal (crudo y tras alinear),
    // traspaso resto-resto con lo quieto CONGELADO en esa interpolación, y clase de cada par
    // resto-resto profundo según sus huecos en los hitos
    let (mut qdev_raw, mut qdev_al, mut qdev_alz) = (0.0f64, 0.0f64, 0.0f64);
    let (mut frz_peak, mut frz_sum, mut frz_frames) = (0usize, 0usize, 0usize);
    let mut qcls = [0usize; 4];
    let mut rrr = [0usize; 3];
    let mut cutl: [Vec<f64>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let mut touch_cache: std::collections::HashMap<(usize, usize), bool> = Default::default();
    let (mut red_peak, mut red_sum, mut red_frames) = (0usize, 0usize, 0usize);
    let mut qcls_cache: std::collections::HashMap<(usize, usize), usize> = Default::default();
    let (mut rr_peak, mut mr_peak, mut mm_peak) = (0usize, 0usize, 0usize);
    let (mut rr_frames, mut mr_frames) = (0usize, 0usize);
    let pw = |s: f64| if p.pin_lin { s.clamp(0.0, 1.0) } else { s.clamp(0.0, 1.0).powf(p.power) };
    let mut face_hits: std::collections::BTreeMap<usize, usize> = Default::default();
    let n = frames.len();
    for (k, f) in frames.iter().enumerate() {
        let (mx, p99, ei) = strains(&mesh, &f.x, 1e-3);
        let (mmx, mp99) = strains_motion(&mesh, &f.x, f.s, p.power, 1e-3);
        if k > 0 && k + 1 < n {
            mot_max = mot_max.max(mmx);
            mot_p99 = mot_p99.max(mp99);
        }
        if k > 0 && k + 1 < n {
            if mx > smax {
                smax = mx;
                smax_s = f.s;
                let e = mesh.edges[ei];
                let mp = (mesh.paper[e.a].coords + mesh.paper[e.b].coords) * 0.5 * ctx.d;
                smax_at = (mp.x, mp.y);
            }
            if p99 > sp99 {
                sp99 = p99;
                sp99_s = f.s;
            }
        }
        let pp = pen_pairs(&mesh.tris, &p3(&f.x));
        if pp.len() > pen_peak {
            pen_peak = pp.len();
            pen_peak_s = f.s;
        }
        if !pp.is_empty() {
            pen_frames += 1;
        }
        let deep: Vec<(usize, usize)> = pp.iter().copied().filter(|&(a, b)| cross_depth(&mesh, &f.x, a, b) > tau).collect();
        if deep.len() > deep_peak {
            deep_peak = deep.len();
            deep_peak_s = f.s;
        }
        let mut fc = [0usize; 3];
        let mut nred = 0usize;
        for &(a, b) in &deep {
            let (xa, xb) = (moving[mesh.tri_face[a]], moving[mesh.tri_face[b]]);
            let c = if xa && xb { 0 } else if xa || xb { 1 } else { 2 };
            cls[c] += 1;
            fc[c] += 1;
            let cut = cross_depth(&mesh, &f.x, a, b) / tau;
            cutl[c].push(cut);
            // ROJO (umbral visual propuesto): corte > 5τ y el par no se toca en ningún hito
            if cut > 5.0 {
                let key = (a.min(b), a.max(b));
                let touch = *touch_cache.entry(key).or_insert_with(|| {
                    let t = |x: &[tramo::V3]| pair_gap(&mesh, x, a, b).is_some_and(|g| g.0 < tau && g.1 > -tau);
                    t(&mesh.x_hi) || t(&mesh.x_lo)
                });
                if !touch {
                    nred += 1;
                }
            }
            if c == 2 {
                let rm = ring[mesh.tri_face[a]].min(ring[mesh.tri_face[b]]);
                rrr[(rm.max(1) - 1).min(2)] += 1;
                let key = (a.min(b), a.max(b));
                let qc = *qcls_cache.entry(key).or_insert_with(|| quiet_pair_class(&mesh, a, b, tau));
                qcls[qc] += 1;
            }
        }
        red_peak = red_peak.max(nred);
        red_sum += nred;
        red_frames += (nred > 0) as usize;
        mm_peak = mm_peak.max(fc[0]);
        mr_peak = mr_peak.max(fc[1]);
        rr_peak = rr_peak.max(fc[2]);
        rr_frames += (fc[2] > 0) as usize;
        mr_frames += (fc[1] > 0) as usize;
        if !qidx.is_empty() {
            let w = pw(f.s);
            let tgt: Vec<tramo::V3> = (0..mesh.paper.len()).map(|i| mesh.x_lo[i] + (mesh.x_hi[i] - mesh.x_lo[i]) * w).collect();
            for &i in &qidx {
                qdev_raw = qdev_raw.max((f.x[i] - tgt[i]).norm());
            }
            let (r, t) = kabsch_sub(&tgt, &f.x, &qidx);
            let mut xf = f.x.clone();
            for &i in &qidx {
                let al = r * tgt[i] + t;
                let dv = f.x[i] - al;
                qdev_al = qdev_al.max(dv.norm());
                qdev_alz = qdev_alz.max((r.transpose() * dv).z.abs());
                xf[i] = al;
            }
            let fz = pen_pairs(&mesh.tris, &p3(&xf))
                .iter()
                .filter(|&&(a, b)| !moving[mesh.tri_face[a]] && !moving[mesh.tri_face[b]] && cross_depth(&mesh, &xf, a, b) > tau)
                .count();
            frz_peak = frz_peak.max(fz);
            frz_sum += fz;
            frz_frames += (fz > 0) as usize;
        }
        if !deep.is_empty() {
            deep_frames += 1;
        }
        let mut tl: Vec<usize> = deep.iter().flat_map(|&(a, b)| [a, b]).collect();
        tl.sort_unstable();
        tl.dedup();
        for &t in &tl {
            *face_hits.entry(mesh.tri_face[t]).or_default() += 1;
        }
        pen.push(tl);
    }
    let (_, sp99_hi, _) = strains(&mesh, &mesh.x_hi, 1e-3);
    let (_, sp99_lo, _) = strains(&mesh, &mesh.x_lo, 1e-3);
    let mut top: Vec<(usize, usize)> = face_hits.iter().map(|(&f, &c)| (c, f)).collect();
    top.sort_by(|a, b| b.cmp(a));
    let zones: Vec<String> = top
        .iter()
        .take(6)
        .map(|&(c, f)| {
            let (x, y) = face_center(ctx, f);
            format!("cara{f}({x:.2};{y:.2})x{c}")
        })
        .collect();
    let (r, t) = kabsch(end, &mesh.x_lo);
    let join = end.iter().zip(&mesh.x_lo).map(|(p, q)| (r * p + t - q).norm()).fold(0.0, f64::max);
    let ok = rms <= 5e-3 && (sg_ok == sg_n || sg_ok_rel) && !st.capped;
    let bytes = n * mesh.paper.len() * 12;
    let line = format!(
        "TRAMO {label}: {} pliegues cambian {:?}; malla {} nodos/{} tri (fusionados {}, quitados {}, no conformes {}, celdas fallidas {}); Möller en hitos hi {} lo {}; ¿LLEGA? {} (RMS al hito {:.3}%·D, salto de empalme {:.3}%·D, signos {}/{} malos {:?} (malos ya en el propio hito lo {:?}), E fin {:.2e}, |g| {:.1e}); fotogramas {} ({} intermedios de salto; saltos {:?}); desplazamiento máx {:.3}%·D (s={:.3}) p99 {:.3}%·D; estirado en vuelo máx {:.2}% (s={:.3}, papel ({:.3};{:.3})) p99 máx {:.2}% (s={:.3}); estirado p99 de los hitos hi {:.2}% lo {:.2}%; estirado PROPIO del movimiento máx {:.2}% p99 máx {:.3}%; TRASPASO Möller estricto pico {} pares (s={:.3}), {:.1}% de fotogramas; PROFUNDO (corte > τ) pico {} pares (s={:.3}), {:.1}% de fotogramas, pares·fotograma grupo-grupo {} grupo-resto {} resto-resto {}, zonas {:?}; malla {:.2} s, marcha {:.1} s ({} resoluciones, {} pasos GN x {} u = {} unidades, {} reintentos, {} sin converger{}), medir {:.1} s; {} KB f32",
        changed.len(),
        changed,
        mesh.paper.len(),
        mesh.tris.len(),
        mesh.merged,
        mesh.dropped,
        mesh.nonmanifold,
        mesh.failed_cells,
        pen_hi,
        pen_lo,
        if ok { "SÍ" } else { "NO" },
        100.0 * rms,
        100.0 * join,
        sg_ok,
        sg_n,
        sg_bad,
        signs_at(&mesh, &mesh.x_lo, lo).2,
        st.energy_end,
        st.gmax_end,
        n,
        frames.iter().filter(|f| f.snap).count(),
        st.jumps.iter().map(|j| format!("s={:.3}:{:.1}%", j.0, 100.0 * j.1)).collect::<Vec<_>>(),
        100.0 * dmax,
        dmax_s,
        100.0 * dp99,
        100.0 * smax,
        smax_s,
        smax_at.0,
        smax_at.1,
        100.0 * sp99,
        sp99_s,
        100.0 * sp99_hi,
        100.0 * sp99_lo,
        100.0 * mot_max,
        100.0 * mot_p99,
        pen_peak,
        pen_peak_s,
        100.0 * pen_frames as f64 / n as f64,
        deep_peak,
        deep_peak_s,
        100.0 * deep_frames as f64 / n as f64,
        cls[0], cls[1], cls[2],
        zones,
        build_s,
        st.secs,
        st.solves,
        st.lm_steps,
        st.step_cost,
        st.units,
        st.retries,
        st.unconverged,
        if st.capped { ", TOPE" } else { "" },
        tm.elapsed().as_secs_f64(),
        bytes / 1024
    );
    let qq_tot = qcls.iter().sum::<usize>().max(1) as f64;
    // largo del corte (en τ) de los pares profundos por clase: percentiles y cuántos pares·fot.
    // pasarían cada umbral
    let cut_desc = |v: &mut Vec<f64>| -> String {
        if v.is_empty() {
            return "—".into();
        }
        v.sort_by(|a, b| a.total_cmp(b));
        let pc = |p: f64| v[((v.len() as f64 * p) as usize).min(v.len() - 1)];
        let over = |t: f64| v.iter().filter(|&&x| x > t).count();
        format!(
            "p50 {:.1} p90 {:.1} p99 {:.1} máx {:.0}; >2τ {} >5τ {} >10τ {} >50τ {}",
            pc(0.5),
            pc(0.9),
            pc(0.99),
            v[v.len() - 1],
            over(2.0),
            over(5.0),
            over(10.0),
            over(50.0)
        )
    };
    let cuts = format!("CORTE/τ mm [{}] | mr [{}] | rr [{}]", cut_desc(&mut cutl[0]), cut_desc(&mut cutl[1]), cut_desc(&mut cutl[2]));
    let line = format!(
        "{line}\n   T1f {label}: PROFUNDO por clase: resto-resto pico {rr_peak} ({:.1}% fot.) | móvil-resto pico {mr_peak} ({:.1}% fot.) | móvil-móvil pico {mm_peak}; integral rr {} mr {} mm {}; pares rr según sus huecos en los hitos: invierten {:.1}% | se tocan (<τ) {:.1}% | separados ≥τ {:.1}% | sin solape {:.1}%; rr por anillo mínimo del par (1 = solapa que toca al grupo) 1: {} 2: {} ≥3: {}; desvío de lo quieto respecto de la interpolación lineal: crudo {:.1} τ, alineado {:.1} τ (z {:.1} τ); rr con lo quieto CONGELADO en la interpolación: pico {frz_peak}, integral {frz_sum}, {:.1}% fot.{}",
        100.0 * rr_frames as f64 / n as f64,
        100.0 * mr_frames as f64 / n as f64,
        cls[2],
        cls[1],
        cls[0],
        100.0 * qcls[0] as f64 / qq_tot,
        100.0 * qcls[1] as f64 / qq_tot,
        100.0 * qcls[2] as f64 / qq_tot,
        100.0 * qcls[3] as f64 / qq_tot,
        rrr[0],
        rrr[1],
        rrr[2],
        qdev_raw / tau,
        qdev_al / tau,
        qdev_alz / tau,
        100.0 * frz_frames as f64 / n as f64,
        if p.pin_k > 0.0 { format!(" [PIN k={:e} {}]", p.pin_k, if p.pin_lin { "lineal" } else { "s^4" }) } else { String::new() }
    );
    let line = format!(
        "{line}\n   T1f {label}: {cuts}\n   T1f {label}: ROJO (corte > 5τ y par que no se toca en ningún hito): pico {red_peak}, integral {red_sum}, {:.1}% fot.",
        100.0 * red_frames as f64 / n as f64
    );
    TramoOut { label: label.into(), mesh, frames, pen, line, ok }
}

/// F4-T1f: huecos con signo `z_b − z_a` (mín, máx) en puntos de muestra (baricéntricos fijos de
/// los dos triángulos) donde los dos cubren el mismo (x, y) en la configuración `x`. `None` si
/// no comparten ningún punto de muestra (no se solapan en planta).
fn pair_gap(m: &tramo::TMesh, x: &[tramo::V3], a: usize, b: usize) -> Option<(f64, f64)> {
    let (ta, tb) = (m.tris[a], m.tris[b]);
    let pa = ta.map(|v| nalgebra::Point2::new(x[v].x, x[v].y));
    let pb = tb.map(|v| nalgebra::Point2::new(x[v].x, x[v].y));
    const W: [[f64; 3]; 10] = [
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0],
        [0.5, 0.5, 0.0],
        [0.0, 0.5, 0.5],
        [0.5, 0.0, 0.5],
        [4.0 / 6.0, 1.0 / 6.0, 1.0 / 6.0],
        [1.0 / 6.0, 4.0 / 6.0, 1.0 / 6.0],
        [1.0 / 6.0, 1.0 / 6.0, 4.0 / 6.0],
    ];
    let mut samples = Vec::with_capacity(20);
    for p in [&pa, &pb] {
        for w in &W {
            samples.push(nalgebra::Point2::from(p[0].coords * w[0] + p[1].coords * w[1] + p[2].coords * w[2]));
        }
    }
    let (mut lo, mut hi, mut any) = (f64::MAX, f64::MIN, false);
    for p in samples {
        let la = bary(&pa, p);
        let lb = bary(&pb, p);
        if !(la.iter().chain(&lb).all(|v| v.is_finite())) {
            continue;
        }
        let e = -1e-7;
        if la.iter().any(|&v| v < e) || lb.iter().any(|&v| v < e) {
            continue;
        }
        let za: f64 = (0..3).map(|i| la[i] * x[ta[i]].z).sum();
        let zb: f64 = (0..3).map(|i| lb[i] * x[tb[i]].z).sum();
        lo = lo.min(zb - za);
        hi = hi.max(zb - za);
        any = true;
    }
    any.then_some((lo, hi))
}

/// Clase de un par de triángulos quietos según su hueco en los dos hitos: 0 = el orden se
/// INVIERTE (o el signo cambia dentro de un extremo), 1 = mismo orden pero a menos de τ en algún
/// extremo (capas que se tocan / pellizco), 2 = separados ≥ τ y mismo orden en los dos extremos
/// (la interpolación lineal NO puede cruzarlos), 3 = no se solapan en planta en algún extremo.
fn quiet_pair_class(m: &tramo::TMesh, a: usize, b: usize, tau: f64) -> usize {
    let (Some(h), Some(l)) = (pair_gap(m, &m.x_hi, a, b), pair_gap(m, &m.x_lo, a, b)) else { return 3 };
    // tocarse (hueco 0 en una arista) no es invertir: el signo lo da el lado que no es 0
    let z0 = 1e-3 * tau;
    let sgn = |g: (f64, f64)| if g.0 >= -z0 && g.1 > z0 { 1 } else if g.1 <= z0 && g.0 < -z0 { -1 } else if g.0.abs() <= z0 && g.1.abs() <= z0 { 2 } else { 0 };
    let (sh, sl) = (sgn(h), sgn(l));
    if sh == 0 || sl == 0 || (sh != sl && sh != 2 && sl != 2) {
        return 0;
    }
    if sh == 2 || sl == 2 {
        return 1;
    }
    let mn = |g: (f64, f64)| g.0.abs().min(g.1.abs());
    if mn(h) < 0.99 * tau || mn(l) < 0.99 * tau {
        1
    } else {
        2
    }
}

/// Kabsch sobre un subconjunto de nodos: (R, t) que lleva `src[i]` sobre `dst[i]`, i ∈ `sel`.
fn kabsch_sub(src: &[tramo::V3], dst: &[tramo::V3], sel: &[usize]) -> (nalgebra::Matrix3<f64>, tramo::V3) {
    let a: Vec<tramo::V3> = sel.iter().map(|&i| src[i]).collect();
    let b: Vec<tramo::V3> = sel.iter().map(|&i| dst[i]).collect();
    tramo::kabsch(&a, &b)
}

/// F4-T1f: la parte QUIETA de un tramo entre sus dos hitos: cuántos nodos y caras cambian de
/// altura y cuánto (en τ), y el traspaso profundo resto-resto de la interpolación LINEAL de las
/// posiciones entre los dos hitos (sin solver).
fn quiet_report(m: &tramo::TMesh, moving: &[bool], qn: &[bool], tau: f64) -> String {
    let nn = m.paper.len();
    let q: Vec<usize> = (0..nn).filter(|&i| qn[i]).collect();
    let (mut dzmax, mut dxymax) = (0.0f64, 0.0f64);
    let mut hist: std::collections::BTreeMap<i64, usize> = Default::default();
    let mut changed_node = vec![false; nn];
    for &i in &q {
        let d = m.x_lo[i] - m.x_hi[i];
        dzmax = dzmax.max(d.z.abs());
        dxymax = dxymax.max((d.x * d.x + d.y * d.y).sqrt());
        *hist.entry((d.z / tau).round() as i64).or_default() += 1;
        changed_node[i] = d.z.abs() > 0.5 * tau;
    }
    let mut qfaces: BTreeSet<usize> = BTreeSet::new();
    let mut chfaces: BTreeSet<usize> = BTreeSet::new();
    for (t, tri) in m.tris.iter().enumerate() {
        let f = m.tri_face[t];
        if moving[f] {
            continue;
        }
        qfaces.insert(f);
        if tri.iter().any(|&v| changed_node[v]) {
            chfaces.insert(f);
        }
    }
    let mut lerp = Vec::new();
    for w in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let xw: Vec<tramo::V3> = (0..nn).map(|i| m.x_lo[i] + (m.x_hi[i] - m.x_lo[i]) * w).collect();
        let pp = pen_pairs(&m.tris, &tramo::p3(&xw));
        let qq = pp
            .iter()
            .filter(|&&(a, b)| !moving[m.tri_face[a]] && !moving[m.tri_face[b]] && cross_depth(m, &xw, a, b) > tau)
            .count();
        lerp.push(format!("w={w}: {qq}"));
    }
    format!(
        "QUIETO (τ = {tau:.3e}·D): {} nodos quietos de {nn}; |Δxy| máx {:.2e} τ; |Δz| máx {:.1} τ; nodos que cambian de escalón {} ({:.1}%); caras quietas {} de las que cambian de altura {}; Δz/τ histograma {:?}; traspaso profundo resto-resto de la interpolación LINEAL entre hitos {}",
        q.len(),
        dxymax / tau,
        dzmax / tau,
        changed_node.iter().filter(|b| **b).count(),
        100.0 * changed_node.iter().filter(|b| **b).count() as f64 / q.len().max(1) as f64,
        qfaces.len(),
        chfaces.len(),
        hist,
        lerp.join(", ")
    )
}

/// LARGO del segmento en que se cortan dos triángulos que se atraviesan (Möller ya dijo que
/// sí). Un pellizco (capas a distancia 0 que un redondeo cruza en una esquina) da un segmento
/// diminuto; una solapa que atraviesa una capa da un corte del tamaño de los triángulos.
fn cross_depth(m: &tramo::TMesh, x: &[tramo::V3], a: usize, b: usize) -> f64 {
    let (ta, tb) = (m.tris[a], m.tris[b]);
    let na = (x[ta[1]] - x[ta[0]]).cross(&(x[ta[2]] - x[ta[0]]));
    let nb = (x[tb[1]] - x[tb[0]]).cross(&(x[tb[2]] - x[tb[0]]));
    let d = na.cross(&nb);
    if d.norm() < 1e-300 {
        return 0.0;
    }
    let d = d.normalize();
    // intervalo (proyectado sobre d) de la parte de `t` que cae en el plano del otro (n, p0)
    let interval = |t: [usize; 3], n: &tramo::V3, p0: &tramo::V3| -> Option<(f64, f64)> {
        let s: Vec<f64> = t.iter().map(|&v| (x[v] - p0).dot(n)).collect();
        let mut pts: Vec<f64> = Vec::new();
        for e in 0..3 {
            let (i, j) = (e, (e + 1) % 3);
            if s[i] == 0.0 {
                pts.push(x[t[i]].dot(&d));
            }
            if (s[i] > 0.0 && s[j] < 0.0) || (s[i] < 0.0 && s[j] > 0.0) {
                let u = s[i] / (s[i] - s[j]);
                pts.push((x[t[i]] + (x[t[j]] - x[t[i]]) * u).dot(&d));
            }
        }
        if pts.is_empty() {
            return None;
        }
        let lo = pts.iter().cloned().fold(f64::MAX, f64::min);
        let hi = pts.iter().cloned().fold(f64::MIN, f64::max);
        Some((lo, hi))
    };
    let (Some(ia), Some(ib)) = (interval(ta, &nb, &x[tb[0]]), interval(tb, &na, &x[ta[0]])) else { return 0.0 };
    (ia.1.min(ib.1) - ia.0.max(ib.0)).max(0.0)
}

/// Fase A: hitos a mano y pista por tramos. `SEL="9,8,7,5,1,0"` (índices de la cadena, de la
/// grulla al papel), `ONLY="k1,k2"` (tramos a correr, 0 = el primero de SEL).
#[test]
#[ignore = "spike F4-T1e: fase A"]
fn etapas_fase_a() {
    let (_cp, ctx) = crane();
    let mut log = Vec::new();
    let t0 = std::time::Instant::now();
    let chain = crane_chain(&ctx, &mut log);
    let hitos_s = t0.elapsed().as_secs_f64();
    for l in &log {
        println!("  {l}");
    }
    for (i, h) in chain.iter().enumerate() {
        let tris: Vec<[usize; 3]> = h.fig.triangles.iter().map(|t| [t.nodes[0] as usize, t.nodes[1] as usize, t.nodes[2] as usize]).collect();
        println!(
            "H{i} {}: {} pliegues plegados, pila {}, figura {} nodos/{} tri, Möller {} pares ({:.0} ms)",
            h.name,
            h.folded().len(),
            h.fig.stats.max_stack,
            h.fig.nodes.len(),
            h.fig.triangles.len(),
            pen_pairs(&tris, &h.fig.positions_3d()).len(),
            h.ms
        );
    }
    println!("cadena de hitos en {hitos_s:.2} s");
    let sel: Vec<usize> = std::env::var("SEL").unwrap_or("9,8,7,5,1,0".into()).split(',').map(|s| s.parse().unwrap()).collect();
    let only: Option<BTreeSet<usize>> = std::env::var("ONLY").ok().map(|s| s.split(',').map(|x| x.parse().unwrap()).collect());
    let mut p = tramo::Params::default();
    if let Ok(v) = std::env::var("MAX_STEPS") {
        p.max_steps = v.parse().unwrap();
    }
    let mut jobs: Vec<(usize, usize, usize)> = (0..sel.len() - 1)
        .filter(|k| only.as_ref().map_or(true, |o| o.contains(k)))
        .map(|k| (k, sel[k], sel[k + 1]))
        .collect();
    if let Ok(o) = std::env::var("ORDER") {
        let ord: Vec<usize> = o.split(',').map(|s| s.parse().unwrap()).collect();
        jobs.sort_by_key(|j| ord.iter().position(|&k| k == j.0).unwrap_or(usize::MAX));
    }
    let threads: usize = std::env::var("THREADS").ok().and_then(|s| s.parse().ok()).unwrap_or(2);
    let results: std::sync::Mutex<Vec<(usize, TramoOut)>> = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some(&(k, a, b)) = jobs.get(i) else { break };
                let label = format!("T{k} H{a}->H{b} ({} -> {})", chain[a].name, chain[b].name);
                let cal = std::env::var(format!("CAL_{k}")).ok();
                let out = run_tramo(&ctx, &chain[a], &chain[b], &label, cal, p.clone());
                println!("{}", out.line);
                results.lock().unwrap().push((k, out));
            });
        }
    });
    let mut res = results.into_inner().unwrap();
    res.sort_by_key(|r| r.0);
    println!("tramos que llegan: {}/{}", res.iter().filter(|r| r.1.ok).count(), res.len());
    if let Some(out) = out_dir() {
        for (k, r) in &res {
            draw_tramo(&format!("{out}/tramo_{k}.png"), r, 8);
        }
        if res.len() == sel.len() - 1 {
            draw_global(&format!("{out}/crane_etapas_tira.png"), &res);
        }
    }
}

fn tri_panel(m: &tramo::TMesh, x: &[tramo::V3], hl: &[usize], hito: bool) -> Panel {
    let pr = |p: &tramo::V3| nalgebra::Point2::new(p.x - 0.5 * p.y, 0.35 * p.y + 0.8 * p.z + 0.2 * p.x);
    let depth = |p: &tramo::V3| p.x + p.y - p.z;
    let mut order: Vec<usize> = (0..m.tris.len()).collect();
    let dz: Vec<f64> = m.tris.iter().map(|t| t.iter().map(|&v| depth(&x[v])).sum::<f64>()).collect();
    order.sort_by(|a, b| dz[*b].partial_cmp(&dz[*a]).unwrap());
    let mut pan = Panel { fills: Vec::new(), segs: Vec::new() };
    for &ti in &order {
        let t = m.tris[ti];
        let n = (x[t[1]] - x[t[0]]).cross(&(x[t[2]] - x[t[0]]));
        let shade = if n.norm() > 0.0 { 0.5 + 0.5 * n.normalize().z.abs() } else { 0.5 };
        let col = if hl.binary_search(&ti).is_ok() {
            [230, 30, 30, 255]
        } else if n.z >= 0.0 {
            [(120.0 * shade) as u8 + 60, (160.0 * shade) as u8 + 60, 255, 235]
        } else {
            [255, (200.0 * shade) as u8 + 40, (120.0 * shade) as u8, 235]
        };
        pan.fills.push((t.iter().map(|&v| pr(&x[v])).collect(), col));
        let ec = if hito { [0, 0, 0, 160] } else { [50, 50, 50, 50] };
        for e in 0..3 {
            pan.segs.push((pr(&x[t[e]]), pr(&x[t[(e + 1) % 3]]), ec, if hito { 0.8 } else { 0.4 }));
        }
    }
    pan
}

/// Fotogramas repartidos por longitud de arco (desplazamiento acumulado) de un tramo.
fn pick_by_arc(frames: &[tramo::Frame], count: usize) -> Vec<usize> {
    let mut arc = vec![0.0f64];
    for k in 1..frames.len() {
        let d = frames[k].x.iter().zip(&frames[k - 1].x).map(|(a, b)| (a - b).norm()).fold(0.0, f64::max);
        arc.push(arc[k - 1] + d);
    }
    let tot = *arc.last().unwrap();
    (0..count)
        .map(|i| {
            let u = tot * i as f64 / (count - 1).max(1) as f64;
            arc.iter().position(|&a| a >= u - 1e-15).unwrap_or(frames.len() - 1)
        })
        .collect()
}

fn draw_tramo(path: &str, r: &TramoOut, count: usize) {
    let ks = pick_by_arc(&r.frames, count);
    let n = r.frames.len();
    let panels: Vec<Panel> = ks.iter().rev().map(|&k| tri_panel(&r.mesh, &r.frames[k].x, &r.pen[k], k == 0 || k + 1 == n)).collect();
    draw_panels(path, &panels, count, 300);
}

/// La pista completa, del papel a la grulla (los tramos se reproducen al revés).
fn draw_global(path: &str, res: &[(usize, TramoOut)]) {
    let mut panels = Vec::new();
    for (_, r) in res.iter().rev() {
        let ks = pick_by_arc(&r.frames, 5);
        let n = r.frames.len();
        for (j, &k) in ks.iter().rev().enumerate() {
            if j == 0 && !panels.is_empty() {
                continue; // el hito ya está como último panel del tramo anterior
            }
            panels.push(tri_panel(&r.mesh, &r.frames[k].x, &r.pen[k], k == 0 || k + 1 == n));
        }
    }
    let cols = 9.min(panels.len());
    draw_panels(path, &panels, cols, 260);
}

/// Diagnóstico de la malla común de cada tramo: aristas cortas, astillas, coste del Cholesky.
#[test]
#[ignore = "spike F4-T1e: mallas"]
fn etapas_mallas() {
    let (_cp, ctx) = crane();
    let mut log = Vec::new();
    let chain = crane_chain(&ctx, &mut log);
    let sel: Vec<usize> = std::env::var("SEL").unwrap_or("9,8,7,5,1,0".into()).split(',').map(|s| s.parse().unwrap()).collect();
    for k in 0..sel.len() - 1 {
        let m = tramo::build_tmesh(&ctx, &chain[sel[k]], &chain[sel[k + 1]]);
        let model = tramo::Model { m: &m, p: tramo::Params::default() };
        let sky = tramo::Skyline::new(m.paper.len(), &model.adjacency());
        let lmin = m.edges.iter().map(|e| e.lp).fold(f64::MAX, f64::min);
        let cnt = |t: f64| m.edges.iter().filter(|e| e.lp < t).count();
        let amin = m.area.iter().map(|a| a.0).fold(f64::MAX, f64::min);
        let acnt = |t: f64| m.area.iter().filter(|a| a.0 < t).count();
        println!(
            "T{k} H{}->H{}: {} nodos {} tri {} aristas (fusionados {} nodos, triángulos quitados {}, no conformes {}); lp mín {:.1e}, <1e-5 {}, <1e-4 {}, <1e-3 {}; área mín {:.1e}, <1e-10 {}, <1e-8 {}, <1e-6 {}; Cholesky {} Mflop",
            sel[k], sel[k + 1], m.paper.len(), m.tris.len(), m.edges.len(), m.merged, m.dropped, m.nonmanifold, lmin, cnt(1e-5), cnt(1e-4), cnt(1e-3), amin, acnt(1e-10), acnt(1e-8), acnt(1e-6), sky.flops() / 1_000_000
        );
    }
}

// ================================================================== fase B: hitos automáticos

/// Candidatos a deshacer en un estado: cada recta de pliegues plegados y cada componente a un
/// lado que no sea todo el papel, ordenados por área (la menor primero).
fn undo_candidates(ctx: &Ctx, h: &Hito) -> Vec<(f64, usize, usize)> {
    let nf = ctx.cpc.faces.len();
    let mut seen: BTreeSet<Vec<usize>> = BTreeSet::new();
    let mut out = Vec::new();
    for c in h.folded() {
        let Some(lc) = line_comps(ctx, &h.st, c) else { continue };
        let mut hs = lc.hs.clone();
        hs.sort();
        if !seen.insert(hs) {
            continue;
        }
        for (&comp, &s) in &lc.side {
            if s == 0 {
                continue;
            }
            let faces: Vec<usize> = (0..nf).filter(|&f| lc.comp[f] == comp).collect();
            if faces.len() == nf {
                continue;
            }
            let a: f64 = faces.iter().map(|&f| face_area(&ctx.cpc, f)).sum();
            out.push((a, c, faces[0]));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    out
}

/// Cadena AUTOMÁTICA: desde la figura, deshacer por reflexión el grupo de capas MENOR que dé un
/// estado plano certificado (oráculo: Maekawa + capas), hasta que no quede ninguno; el último
/// estado es el «colapso» que se despliega al papel de una vez. Sin conocimiento del patrón.
fn auto_chain(ctx: &Ctx, log: &mut Vec<String>) -> (Vec<Hito>, usize, usize) {
    let asg0: Vec<CreaseAssignment> = ctx.cpc.creases.iter().map(|c| c.assignment).collect();
    let mut chain = vec![realize_hito(ctx, "figura", asg0, None).expect("figura")];
    let (mut explored, mut realizations) = (0usize, 0usize);
    loop {
        let h = chain.last().unwrap();
        let cands = undo_candidates(ctx, h);
        let mut next = None;
        for (a, c, f) in &cands {
            explored += 1;
            let Ok((asg, x, exp)) = undo_reflect(ctx, h, *c, Some(*f)) else { continue };
            match realize_undo(ctx, &format!("auto{}", chain.len()), asg, &x, &exp, 256, &h.st.maps) {
                Ok((nh, flipped, tries)) => {
                    realizations += tries;
                    let xs: Vec<usize> = (0..x.len()).filter(|&g| x[g]).collect();
                    log.push(format!(
                        "paso {}: recta de {c}, X {} caras ({:.1}% del papel) {:?}, volteados {:?}, quedan {} plegados",
                        chain.len(),
                        xs.len(),
                        100.0 * a / ctx.paper_area(),
                        xs,
                        flipped,
                        nh.folded().len()
                    ));
                    next = Some(nh);
                    break;
                }
                Err(_) => realizations += 1,
            }
        }
        match next {
            Some(nh) => chain.push(nh),
            None => {
                log.push(format!(
                    "sin más grupos que deshacer: {} candidatos; quedan {} plegados (colapso)",
                    cands.len(),
                    h.folded().len()
                ));
                break;
            }
        }
        if chain.len() > 200 {
            break;
        }
    }
    let flat: Vec<CreaseAssignment> = ctx
        .cpc
        .creases
        .iter()
        .map(|c| if c.assignment == CreaseAssignment::Border { c.assignment } else { CreaseAssignment::Flat })
        .collect();
    if chain.last().unwrap().folded().len() > 0 {
        chain.push(realize_hito(ctx, "papel", flat, None).expect("papel"));
    }
    chain.reverse();
    (chain, explored, realizations)
}

#[test]
#[ignore = "spike F4-T1e: fase B"]
fn etapas_fase_b() {
    for (name, cp) in cases() {
        let Some(ctx) = prepare(&name, &cp) else { continue };
        let t0 = std::time::Instant::now();
        let mut log = Vec::new();
        let (chain, explored, real) = auto_chain(&ctx, &mut log);
        let secs = t0.elapsed().as_secs_f64();
        println!(
            "== {name}: {} pliegues plegados en la figura; {} hitos (con papel y figura), {} candidatos explorados, {} realizaciones, {:.2} s",
            chain.last().unwrap().folded().len(),
            chain.len(),
            explored,
            real,
            secs
        );
        for l in &log {
            println!("   {l}");
        }
        let counts: Vec<usize> = chain.iter().map(|h| h.folded().len()).collect();
        println!("   plegados por hito (papel -> figura): {counts:?}");
    }
}

/// Diagnóstico del mal condicionamiento: gradiente por término tras un trozo de marcha.
/// `DIAG_K` = tramo de SEL, `DIAG_S` = s final de la marcha corta.
#[test]
#[ignore = "spike F4-T1e: diagnóstico"]
fn etapas_diag() {
    let (_cp, ctx) = crane();
    let mut log = Vec::new();
    let chain = crane_chain(&ctx, &mut log);
    let sel: Vec<usize> = std::env::var("SEL").unwrap_or("9,8,7,5,1,0".into()).split(',').map(|s| s.parse().unwrap()).collect();
    let k: usize = std::env::var("DIAG_K").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let s_end: f64 = std::env::var("DIAG_S").ok().and_then(|v| v.parse().ok()).unwrap_or(0.95);
    let mesh = tramo::build_tmesh(&ctx, &chain[sel[k]], &chain[sel[k + 1]]);
    let p = tramo::Params::default();
    let model = tramo::Model { m: &mesh, p: p.clone() };
    let cur0 = tramo::initial_cur(&mesh, &mesh.x_hi);
    let (frames, st) = tramo::march(&model, mesh.x_hi.clone(), cur0.clone(), 1.0, s_end);
    let x = &frames.last().unwrap().x;
    let cur = tramo::initial_cur(&mesh, x);
    println!("marcha hasta s={s_end}: {} pasos, {} sin converger, |g| fin {:.2e}", st.lm_steps, st.unconverged, st.gmax_end);
    for (name, kb, ka, kc, kf) in [("barras", 1.0, 0.0, 0.0, 0.0), ("área", 0.0, 1.0, 0.0, 0.0), ("pliegues", 0.0, 0.0, 1e-5, 0.0), ("caras", 0.0, 0.0, 0.0, 1e-5)] {
        let mut q = p.clone();
        q.kb = kb;
        q.ka = ka;
        q.kc = kc;
        q.kf = kf;
        let md = tramo::Model { m: &mesh, p: q };
        let ev = md.eval(x, &cur, s_end, None);
        let mut gi: Vec<(f64, usize)> = ev.g.iter().enumerate().map(|(i, v)| (v.norm(), i)).collect();
        gi.sort_by(|a, b| b.0.total_cmp(&a.0));
        let top: Vec<String> = gi.iter().take(4).map(|(g, i)| format!("nodo {i} |g| {g:.2e} papel ({:.4};{:.4})", mesh.paper[*i].x * ctx.d, mesh.paper[*i].y * ctx.d)).collect();
        println!("  {name}: E {:.3e}, |g| máx {:.3e}; {:?}", ev.e, gi[0].0, top);
    }
    // elementos del nodo peor
    let ev = model.eval(x, &cur, s_end, None);
    let worst = ev.g.iter().enumerate().max_by(|a, b| a.1.norm().total_cmp(&b.1.norm())).unwrap().0;
    for (ti, t) in mesh.tris.iter().enumerate() {
        if t.contains(&worst) {
            let (ap, ah, al) = mesh.area[ti];
            let a3 = 0.5 * (x[t[1]] - x[t[0]]).cross(&(x[t[2]] - x[t[0]])).norm();
            println!("   tri {ti} cara {} área papel {ap:.2e} hi {ah:.2e} lo {al:.2e} ahora {a3:.2e}", mesh.tri_face[ti]);
        }
    }
    for e in &mesh.edges {
        if e.a == worst || e.b == worst {
            println!("   arista lp {:.2e} lhi {:.2e} llo {:.2e} ahora {:.2e}", e.lp, e.lhi, e.llo, (x[e.a] - x[e.b]).norm());
        }
    }
}

/// Fase B: el tramo del «colapso» (último hito automático -> papel) de cada patrón, y si
/// `TODOS=1` todos sus tramos. `MAX_STEPS` acota el trabajo.
#[test]
#[ignore = "spike F4-T1e: fase B, tramos"]
fn etapas_fase_b_tramos() {
    let mut p = tramo::Params::default();
    if let Ok(v) = std::env::var("MAX_STEPS") {
        p.max_steps = v.parse().unwrap();
    }
    let all = std::env::var("TODOS").is_ok();
    for (name, cp) in cases() {
        let Some(ctx) = prepare(&name, &cp) else { continue };
        let mut log = Vec::new();
        let (chain, _, _) = auto_chain(&ctx, &mut log);
        let n = chain.len();
        // KS=last: solo el tramo de la FIGURA al primer hito (el primer paso por etapas)
        let ks: Vec<usize> = if std::env::var("KS").as_deref() == Ok("last") {
            vec![n - 2]
        } else if all {
            (0..n - 1).collect()
        } else {
            vec![0]
        };
        for k in ks {
            let (lo, hi) = (&chain[k], &chain[k + 1]);
            let label = format!("{name} H{}->H{} ({} -> {} plegados)", k + 1, k, hi.folded().len(), lo.folded().len());
            let out = run_tramo(&ctx, hi, lo, &label, None, p.clone());
            println!("{}", out.line);
            if let Some(dir) = out_dir() {
                draw_tramo(&format!("{dir}/b_{name}_{k}.png"), &out, 6);
            }
        }
    }
}

/// T0: ángulo de las bisagras del ala bajo el GIRO RÍGIDO del grupo frente al objetivo.
#[test]
#[ignore = "spike F4-T1e: diagnóstico del ala"]
fn etapas_diag_ala() {
    let (_cp, ctx) = crane();
    let mut log = Vec::new();
    let chain = crane_chain(&ctx, &mut log);
    let (hi, lo) = (&chain[9], &chain[8]);
    let mesh = tramo::build_tmesh(&ctx, hi, lo);
    let g = make_guide(&ctx, hi, &mesh, 59).unwrap();
    let mut stats: std::collections::BTreeMap<usize, (usize, usize, f64)> = Default::default();
    for &s in &[0.75f64, 0.5, 0.25, 0.0] {
        let r = g.rotate(&mesh.x_hi, g.sign * std::f64::consts::PI * (1.0 - s));
        let model = tramo::Model { m: &mesh, p: tramo::Params::default() };
        let cur = tramo::initial_cur(&mesh, &mesh.x_hi);
        // ángulos siguiendo el giro desde s = 1 en 20 pasos (desenrollado continuo)
        let mut cur2 = cur.clone();
        for k in 1..=20 {
            let rr = g.rotate(&mesh.x_hi, g.sign * std::f64::consts::PI * (1.0 - s) * k as f64 / 20.0);
            for (hi_i, h) in mesh.hinges.iter().enumerate() {
                if let Some((t, _)) = tramo::dihedral(&rr[h.c], &rr[h.d], &rr[h.a], &rr[h.b]) {
                    cur2[hi_i] = tramo::unwrap(t, cur2[hi_i]);
                }
            }
        }
        let _ = r;
        for (hi_i, h) in mesh.hinges.iter().enumerate() {
            let Some(c) = h.crease else { continue };
            if hi.asg[c] == lo.asg[c] {
                continue;
            }
            let tgt = model.target(h, s);
            let e = stats.entry(c).or_insert((0, 0, 0.0));
            e.0 += 1;
            if (cur2[hi_i] - tgt).abs() > 0.5 {
                e.1 += 1;
            }
            e.2 = e.2.max((cur2[hi_i] - tgt).abs());
        }
        let _ = cur;
        println!("s={s}: hecho");
    }
    for (c, (n, bad, mx)) in &stats {
        println!("pliegue {c} ({:?}): {n} bisagras·s, {bad} lejos del objetivo (>0,5 rad), peor {mx:.2} rad", hi.asg[*c]);
    }
}

/// T0: energía en s = 0 del hito exacto y del giro rígido de π, y relajación desde el giro.
#[test]
#[ignore = "spike F4-T1e: diagnóstico del ala 2"]
fn etapas_diag_ala2() {
    let (_cp, ctx) = crane();
    let mut log = Vec::new();
    let chain = crane_chain(&ctx, &mut log);
    let (hi, lo) = (&chain[9], &chain[8]);
    let mesh = tramo::build_tmesh(&ctx, hi, lo);
    let g = make_guide(&ctx, hi, &mesh, 59).unwrap();
    let mut p = tramo::Params::default();
    p.gtol = 1e-7;
    let model = tramo::Model { m: &mesh, p };
    // cur siguiendo el giro (desenrollado continuo)
    let mut cur = tramo::initial_cur(&mesh, &mesh.x_hi);
    let mut xr = mesh.x_hi.clone();
    for k in 1..=40 {
        xr = g.rotate(&mesh.x_hi, g.sign * std::f64::consts::PI * k as f64 / 40.0);
        for (i, h) in mesh.hinges.iter().enumerate() {
            if let Some((t, _)) = tramo::dihedral(&xr[h.c], &xr[h.d], &xr[h.a], &xr[h.b]) {
                cur[i] = tramo::unwrap(t, cur[i]);
            }
        }
    }
    let curlo: Vec<f64> = mesh.hinges.iter().map(|h| h.th_lo).collect();
    let e_lo = model.eval(&mesh.x_lo, &curlo, 0.0, None).e;
    let e_rot = model.eval(&xr, &cur, 0.0, None).e;
    println!("E(hito lo) {e_lo:.3e}; E(giro rígido π) {e_rot:.3e}; RMS giro->lo {:.3}%·D", 100.0 * tramo::rms_aligned(&xr, &mesh.x_lo));
    // bisagras peor servidas en el giro
    let mut worst: Vec<(f64, usize)> = mesh.hinges.iter().enumerate().map(|(i, h)| ((cur[i] - model.target(h, 0.0)).abs(), i)).collect();
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    for &(d, i) in worst.iter().take(8) {
        let h = &mesh.hinges[i];
        println!("   bisagra {i} pliegue {:?} ({:?}->{:?}) θ_hi {:.2} θ_lo {:.2} giro {:.2} |Δ| {d:.2}", h.crease, h.crease.map(|c| hi.asg[c]), h.crease.map(|c| lo.asg[c]), h.th_hi, h.th_lo, cur[i]);
    }
    let (fr, st) = tramo::march(&model, xr.clone(), cur.clone(), 0.0, 0.0);
    let end = &fr.last().unwrap().x;
    println!("relajado desde el giro: E {:.3e} |g| {:.1e}, RMS a lo {:.3}%·D, {} pasos", st.energy_end, st.gmax_end, 100.0 * tramo::rms_aligned(end, &mesh.x_lo), st.lm_steps);
}
