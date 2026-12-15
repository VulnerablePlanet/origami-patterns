//! MEDIDA del `dragon_drop_cp.pdf` de Lang (archivo LOCAL del usuario; nunca sale de la maquina).
//! Todo `#[ignore]`: es un arnes de medida, no una garantia. Si el archivo no esta, lo dice y sale.
//!
//! Variable: `ORIGAMI_IMG_DIR` (carpeta con `dragon_drop_cp.pdf`).

use engine::cp::{CreaseAssignment, CreasePattern};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn pdf_bytes() -> Option<Vec<u8>> {
    let dir = std::env::var_os("ORIGAMI_IMG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\sergi\OneDrive\Pictures\origami"));
    std::fs::read(dir.join("dragon_drop_cp.pdf")).ok()
}

/// Un tramo crudo del PDF con su clase de trazo (color CMYK, grosor, guion).
#[derive(Debug, Clone)]
struct Tramo {
    a: (f64, f64),
    b: (f64, f64),
    clase: String,
}

/// Lector MINIMO del content stream (el del dragon no esta comprimido): `K`, `w`, `d`, `m`, `l`, `S`.
fn tramos_crudos(bytes: &[u8]) -> Vec<Tramo> {
    let texto = String::from_utf8_lossy(bytes);
    let ini = texto.find("stream").expect("stream") + 6;
    let fin = texto.find("endstream").expect("endstream");
    let mut nums: Vec<f64> = Vec::new();
    let (mut color, mut ancho, mut guion, mut arr) = ([0.0; 4], 1.0, false, false);
    let mut cur: Option<(f64, f64)> = None;
    let mut pend: Vec<((f64, f64), (f64, f64))> = Vec::new();
    let mut out = Vec::new();
    for tok in texto[ini..fin].split_whitespace() {
        if let Ok(n) = tok.parse::<f64>() {
            nums.push(n);
            continue;
        }
        if tok.contains('[') {
            arr = !tok.starts_with("[]");
            continue;
        }
        if tok.starts_with(']') {
            continue;
        }
        match tok {
            "K" => {
                let v = &nums[nums.len() - 4..];
                color = [v[0], v[1], v[2], v[3]];
            }
            "w" => ancho = *nums.last().unwrap(),
            "d" => guion = arr,
            "m" => cur = Some((nums[nums.len() - 2], nums[nums.len() - 1])),
            "l" => {
                let p = (nums[nums.len() - 2], nums[nums.len() - 1]);
                pend.push((cur.unwrap(), p));
                cur = Some(p);
            }
            "S" => {
                let clase = format!(
                    "cmyk({},{},{},{}) w{} {}",
                    color[0],
                    color[1],
                    color[2],
                    color[3],
                    ancho,
                    if guion { "guion" } else { "continuo" }
                );
                for (a, b) in pend.drain(..) {
                    out.push(Tramo { a, b, clase: clase.clone() });
                }
            }
            _ => {}
        }
        nums.clear();
    }
    out
}

fn dist_seg(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t =
        if l2 <= 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) };
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

fn largo(t: &Tramo) -> f64 {
    ((t.b.0 - t.a.0).powi(2) + (t.b.1 - t.a.1).powi(2)).sqrt()
}

/// El camino de la app: parse_pdf -> documento por caja envolvente -> planarizado.
fn importado(bytes: &[u8]) -> (CreasePattern, Vec<formats::pdf_import::PdfNote>) {
    let out = formats::pdf_import::parse_pdf(bytes).expect("pdf");
    let imported = editor_core::import::document_from_crease_pattern_with(
        &out.cp,
        &editor_core::import::ImportOptions {
            grid_divisions: 1,
            paper_fallback: editor_core::import::PaperFallback::BoundingBox,
            roles: None,
        },
    )
    .expect("import");
    (imported.document.to_crease_pattern().expect("planarizar"), out.notes)
}

/// La clase de cada crease del patron importado: el tramo crudo mas cercano a su punto medio.
fn clase_de_creases(cp: &CreasePattern, crudos: &[Tramo]) -> (Vec<String>, f64, usize) {
    let mut peor = 0.0f64;
    let mut ambiguas = 0;
    let off = crudos
        .iter()
        .flat_map(|t| [t.a, t.b])
        .fold((f64::MAX, f64::MAX), |o, p| (o.0.min(p.0), o.1.min(p.1)));
    let clases = cp
        .creases
        .iter()
        .map(|c| {
            let (p, q) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
            // El import traslada el papel a la esquina: se deshace para comparar con el PDF.
            let m = ((p.x + q.x) / 2.0 + off.0, (p.y + q.y) / 2.0 + off.1);
            // El gris (auxiliar) no entra como crease: se excluye, porque en el dragon cae
            // ENCIMA de una diagonal azul y robaria su clase.
            let mut d: Vec<(f64, &String)> = crudos
                .iter()
                .filter(|t| !t.clase.starts_with("cmyk(0,0,0,0.5)"))
                .map(|t| (dist_seg(m, t.a, t.b), &t.clase))
                .collect();
            d.sort_by(|x, y| x.0.total_cmp(&y.0));
            peor = peor.max(d[0].0);
            if d.iter().skip(1).any(|(dd, k)| *dd < d[0].0 + 0.2 && *k != d[0].1) {
                ambiguas += 1;
            }
            if c.assignment == CreaseAssignment::Border {
                "BORDE".to_string()
            } else {
                d[0].1.clone()
            }
        })
        .collect();
    (clases, peor, ambiguas)
}

/// Estrella de cada vertice interior: (angulo, indice de crease) ordenados.
fn estrellas(cp: &CreasePattern) -> Vec<Option<Vec<(f64, usize)>>> {
    let n = cp.vertices.len();
    let mut borde = vec![false; n];
    let mut est: Vec<Vec<(f64, usize)>> = vec![Vec::new(); n];
    for (i, c) in cp.creases.iter().enumerate() {
        if matches!(c.assignment, CreaseAssignment::Border | CreaseAssignment::Cut) {
            borde[c.v0] = true;
            borde[c.v1] = true;
            continue;
        }
        for (v, w) in [(c.v0, c.v1), (c.v1, c.v0)] {
            let d = cp.vertices[w].position - cp.vertices[v].position;
            est[v].push((d.y.atan2(d.x), i));
        }
    }
    (0..n)
        .map(|v| {
            if borde[v] || cp.vertices[v].is_boundary || est[v].is_empty() {
                return None;
            }
            let mut e = est[v].clone();
            e.sort_by(|a, b| a.0.total_cmp(&b.0));
            Some(e)
        })
        .collect()
}

fn sectores(angs: &[f64]) -> Vec<f64> {
    let k = angs.len();
    (0..k)
        .map(|i| {
            let mut s = angs[(i + 1) % k] - angs[i];
            if s <= 0.0 {
                s += std::f64::consts::TAU;
            }
            s
        })
        .collect()
}

fn residuo_kawasaki(sec: &[f64]) -> f64 {
    let alt: f64 = sec.iter().enumerate().map(|(i, s)| if i % 2 == 0 { *s } else { -*s }).sum();
    alt.abs()
}

#[test]
#[ignore]
fn inventario_y_mapeos() {
    let Some(bytes) = pdf_bytes() else {
        println!("sin archivo");
        return;
    };
    let crudos = tramos_crudos(&bytes);
    // Caja del papel (el contorno negro).
    let (mut minx, mut maxx, mut miny, mut maxy) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for t in &crudos {
        for p in [t.a, t.b] {
            minx = minx.min(p.0);
            maxx = maxx.max(p.0);
            miny = miny.min(p.1);
            maxy = maxy.max(p.1);
        }
    }
    println!("caja cruda x[{minx},{maxx}] y[{miny},{maxy}] tramos={}", crudos.len());
    let mut inv: BTreeMap<String, (usize, f64, usize, usize, usize)> = BTreeMap::new();
    for t in &crudos {
        let e = inv.entry(t.clase.clone()).or_default();
        e.0 += 1;
        e.1 += largo(t);
        let sobre = |u: f64, v: f64, r: f64| (u - r).abs() < 0.5 && (v - r).abs() < 0.5;
        if sobre(t.a.0, t.b.0, minx)
            || sobre(t.a.0, t.b.0, maxx)
            || sobre(t.a.1, t.b.1, miny)
            || sobre(t.a.1, t.b.1, maxy)
        {
            e.2 += 1;
        }
        let ang = (t.b.1 - t.a.1).atan2(t.b.0 - t.a.0).to_degrees().rem_euclid(180.0);
        if (ang % 90.0).min(90.0 - ang % 90.0) < 0.5 {
            e.3 += 1;
        } else if ((ang - 45.0).rem_euclid(90.0)).min(90.0 - (ang - 45.0).rem_euclid(90.0)) < 0.5 {
            e.4 += 1;
        }
    }
    for (k, (n, l, b, ortho, diag)) in &inv {
        println!(
            "CLASE {k}: tramos={n} largo={l:.1} sobre-borde={b} ortogonales={ortho} a45={diag}"
        );
    }

    let (cp, notes) = importado(&bytes);
    println!("notas del import: {notes:?}");
    let (clases, peor, ambiguas) = clase_de_creases(&cp, &crudos);
    println!(
        "importado: v={} c={} f={} | clase por punto medio: peor distancia {peor:.4}, ambiguas {ambiguas}",
        cp.vertices.len(),
        cp.creases.len(),
        cp.faces.len()
    );
    let mut cruce: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (c, k) in cp.creases.iter().zip(&clases) {
        *cruce.entry((k.clone(), format!("{:?}", c.assignment))).or_default() += 1;
    }
    for ((k, a), n) in &cruce {
        println!("  clase {k} -> leida como {a}: {n}");
    }

    let est = estrellas(&cp);
    let nombres: Vec<String> =
        inv.keys().filter(|k| !k.starts_with("cmyk(0,0,0,1)")).cloned().collect();
    println!("clases plegables candidatas: {nombres:?}");

    // Existencia de ALGUNA asignacion local (independiente del color), por subconjunto plegado.
    for (titulo, fuera) in [
        ("todo menos gris", vec!["cmyk(0,0,0,0.5)"]),
        ("todo menos gris y azul fino", vec!["cmyk(0,0,0,0.5)", "cmyk(0.65,0.55,0,0)"]),
    ] {
        let (mut n, mut impar, mut alguna, mut kaw) = (0, 0, 0, Vec::new());
        for e in est.iter().flatten() {
            let e: Vec<(f64, usize)> = e
                .iter()
                .copied()
                .filter(|(_, i)| !fuera.iter().any(|f| clases[*i].starts_with(f)))
                .collect();
            if e.is_empty() {
                continue;
            }
            n += 1;
            if e.len() % 2 == 1 {
                impar += 1;
                continue;
            }
            let sec = sectores(&e.iter().map(|x| x.0).collect::<Vec<_>>());
            kaw.push(residuo_kawasaki(&sec));
            if e.len() <= 16
                && engine::flat_fold::count_flat_foldable_assignments(&sec, 2e-3).unwrap_or(0) > 0
            {
                alguna += 1;
            }
        }
        kaw.sort_by(f64::total_cmp);
        let p = |q: f64| kaw[((kaw.len() as f64 - 1.0) * q) as usize];
        println!(
            "[{titulo}] interiores={n} impar={impar} con-alguna-asignacion(tol 2e-3)={alguna} kawasaki p50={:.2e} p90={:.2e} p99={:.2e} max={:.2e} >1e-3:{}",
            p(0.5),
            p(0.9),
            p(0.99),
            p(1.0),
            kaw.iter().filter(|r| **r > 1e-3).count()
        );
    }

    // Los vertices MALOS con todo plegado (menos el gris): grado impar o Kawasaki > 1e-3.
    let corto = |k: &str| -> &'static str {
        match k {
            k if k.starts_with("cmyk(0,0.87") => "rojo",
            k if k.starts_with("cmyk(0.28") => "marron-",
            k if k.starts_with("cmyk(0.65,0.55,0,0) w0.3") => "azul",
            k if k.starts_with("cmyk(0.65,0.55,0,0) w0.7") => "azul-",
            k if k.starts_with("cmyk(0.68") => "verde",
            k if k.starts_with("cmyk(0,0,0,0.5)") => "gris",
            _ => "?",
        }
    };
    for (v, e) in est.iter().enumerate() {
        let Some(e) = e else { continue };
        let e: Vec<(f64, usize)> =
            e.iter().copied().filter(|(_, i)| !clases[*i].starts_with("cmyk(0,0,0,0.5)")).collect();
        let sec = sectores(&e.iter().map(|x| x.0).collect::<Vec<_>>());
        let r = residuo_kawasaki(&sec);
        if e.len() % 2 == 1 || r > 1e-3 {
            let p = cp.vertices[v].position;
            let desc: Vec<String> = e
                .iter()
                .map(|(a, i)| format!("{}@{:.1}", corto(&clases[*i]), a.to_degrees()))
                .collect();
            // Grado en el PDF CRUDO (deshaciendo la traslacion del import a la esquina): un
            // tramo que pasa por el punto cuenta 2; uno que acaba en el, 1 (tolerancia 0,25).
            let q = (p.x + minx, p.y + miny);
            let mut grado_crudo = 0;
            for t in crudos.iter().filter(|t| {
                !t.clase.starts_with("cmyk(0,0,0,0.5)") && !t.clase.starts_with("cmyk(0,0,0,1)")
            }) {
                if dist_seg(q, t.a, t.b) > 0.25 {
                    continue;
                }
                let da = ((t.a.0 - q.0).powi(2) + (t.a.1 - q.1).powi(2)).sqrt();
                let db = ((t.b.0 - q.0).powi(2) + (t.b.1 - q.1).powi(2)).sqrt();
                grado_crudo += if da <= 0.25 || db <= 0.25 { 1 } else { 2 };
            }
            println!(
                "MALO v{v} pdf({:.3},{:.3}) grado={} grado-en-pdf-crudo~{grado_crudo} kaw={r:.2e} [{}]",
                q.0,
                q.1,
                e.len(),
                desc.join(" ")
            );
        }
    }

    // Mapeos clase -> {M, V, F}: 3^k combinaciones, Maekawa sobre los interiores con grado plegado > 0.
    let k = nombres.len();
    let mut res: Vec<(usize, usize, usize, String)> = Vec::new();
    for code in 0..3usize.pow(k as u32) {
        let mut mapa: BTreeMap<&str, i32> = BTreeMap::new();
        let mut c = code;
        let mut desc = String::new();
        for nm in &nombres {
            let x = (c % 3) as i32; // 0 = F, 1 = M, 2 = V
            c /= 3;
            mapa.insert(nm.as_str(), x);
            desc.push_str(&format!(
                "{}={} ",
                &nm[..nm.find(')').unwrap() + 1],
                ["F", "M", "V"][x as usize]
            ));
        }
        let (mut ok, mut tot, mut ok4, mut n4) = (0, 0, 0, 0);
        for e in est.iter().flatten() {
            let (mut m, mut v) = (0i32, 0i32);
            for (_, i) in e {
                match mapa.get(clases[*i].as_str()).copied().unwrap_or(0) {
                    1 => m += 1,
                    2 => v += 1,
                    _ => {}
                }
            }
            if m + v == 0 {
                continue;
            }
            tot += 1;
            if m + v == 4 && e.len() == 4 {
                n4 += 1;
            }
            if (m - v).abs() == 2 {
                ok += 1;
                if m + v == 4 && e.len() == 4 {
                    ok4 += 1;
                }
            }
        }
        res.push((ok, tot, ok4, format!("{desc}| grado4 plegados {n4}")));
    }
    res.sort_by_key(|r| std::cmp::Reverse(r.2));
    for (ok, tot, ok4, d) in res.iter().take(6) {
        println!("MAPEO-TOP {d}: maekawa {ok}/{tot} (grado4 ok {ok4})");
    }
    // Mapeos con nombre (orden de `nombres`: gris, rojo, marron, azul fino, azul guion, verde).
    for (nombre, cod) in [
        ("ACTUAL del import (rojo M, marron V, azul V, verde M)", [0, 1, 2, 2, 2, 1]),
        ("guion=V continuo=M (azul fino M)", [0, 1, 2, 1, 2, 1]),
        (
            "forma generica de Lang (cresta rojo V, verde/marron M, bisagra azul F)",
            [0, 2, 1, 0, 0, 1],
        ),
        ("generica con bisagras M", [0, 2, 1, 1, 1, 1]),
        ("generica con bisagras V", [0, 2, 1, 2, 2, 1]),
        ("todo M", [0, 1, 1, 1, 1, 1]),
    ] {
        let (ok, tot, ok4, d) = {
            let mut mapa: BTreeMap<&str, i32> = BTreeMap::new();
            for (nm, x) in nombres.iter().zip(cod) {
                mapa.insert(nm.as_str(), x);
            }
            let (mut ok, mut tot, mut ok4, mut n4) = (0, 0, 0, 0);
            for e in est.iter().flatten() {
                let (mut m, mut v) = (0i32, 0i32);
                for (_, i) in e {
                    match mapa.get(clases[*i].as_str()).copied().unwrap_or(0) {
                        1 => m += 1,
                        2 => v += 1,
                        _ => {}
                    }
                }
                if m + v == 0 {
                    continue;
                }
                tot += 1;
                let g4 = m + v == 4 && e.len() == 4;
                n4 += g4 as usize;
                if (m - v).abs() == 2 {
                    ok += 1;
                    ok4 += g4 as usize;
                }
            }
            (ok, tot, ok4, n4)
        };
        println!("MAPEO {nombre}: maekawa {ok}/{tot} | grado 4 (de los {d} de grado 4 todo plegado): {ok4}");
    }
}

fn percentiles(mut v: Vec<f64>) -> String {
    if v.is_empty() {
        return "vacio".into();
    }
    v.sort_by(f64::total_cmp);
    let p = |q: f64| v[((v.len() as f64 - 1.0) * q) as usize];
    format!(
        "n={} p50={:.2e} p90={:.2e} p99={:.2e} max={:.2e}",
        v.len(),
        p(0.5),
        p(0.9),
        p(0.99),
        p(1.0)
    )
}

/// De donde viene el ruido de Kawasaki (PDF o import) y si una rejilla lo cierra.
#[test]
#[ignore]
fn ruido_y_rejilla() {
    let Some(bytes) = pdf_bytes() else {
        println!("sin archivo");
        return;
    };
    let crudos = tramos_crudos(&bytes);
    let (mut minx, mut maxx, mut miny) = (f64::MAX, f64::MIN, f64::MAX);
    for t in &crudos {
        for p in [t.a, t.b] {
            minx = minx.min(p.0);
            maxx = maxx.max(p.0);
            miny = miny.min(p.1);
        }
    }
    let paso = (maxx - minx) / 22.0;
    println!("papel {:.3}, paso de rejilla 22 -> {paso:.4}", maxx - minx);
    let a_rejilla = |p: (f64, f64), s: f64| {
        let h = paso / s;
        let fx = (p.0 - minx) / h;
        let fy = (p.1 - miny) / h;
        (((fx - fx.round()) * h).powi(2) + ((fy - fy.round()) * h).powi(2)).sqrt()
    };
    for s in [1.0, 2.0, 3.0, 4.0, 6.0] {
        let d: Vec<f64> = crudos.iter().flat_map(|t| [t.a, t.b]).map(|p| a_rejilla(p, s)).collect();
        let cerca = d.iter().filter(|x| **x <= 0.05).count();
        println!("extremos crudos a rejilla/{s}: {} <=0.05: {cerca}", percentiles(d));
    }
    let (cp, _) = importado(&bytes);
    // Cuanto movio el import cada vertice: distancia al trazo crudo mas cercano.
    let mov: Vec<f64> = cp
        .vertices
        .iter()
        .map(|v| {
            let q = (v.position.x + minx, v.position.y + miny);
            crudos.iter().map(|t| dist_seg(q, t.a, t.b)).fold(f64::MAX, f64::min)
        })
        .collect();
    println!("vertices importados -> trazo crudo mas cercano: {}", percentiles(mov));
    for s in [1.0, 2.0, 6.0] {
        let d: Vec<f64> = cp
            .vertices
            .iter()
            .map(|v| a_rejilla((v.position.x + minx, v.position.y + miny), s))
            .collect();
        let lejos: Vec<String> = cp
            .vertices
            .iter()
            .zip(&d)
            .filter(|(_, x)| **x > 0.1)
            .map(|(v, x)| format!("({:.2},{:.2}):{x:.2}", v.position.x, v.position.y))
            .collect();
        println!(
            "vertices importados a rejilla/{s}: {} | >0.1: {} {:?}",
            percentiles(d),
            lejos.len(),
            lejos.iter().take(12).collect::<Vec<_>>()
        );
    }
    // Regularizacion: llevar cada vertice al punto de rejilla/s mas cercano si esta a <= tol.
    let kaw = |cp: &CreasePattern| -> Vec<f64> {
        estrellas(cp)
            .into_iter()
            .flatten()
            .filter(|e| e.len() % 2 == 0)
            .map(|e| residuo_kawasaki(&sectores(&e.iter().map(|x| x.0).collect::<Vec<_>>())))
            .collect()
    };
    println!(
        "Kawasaki ANTES (pares, todo plegado incl. gris si lo hay): {}",
        percentiles(kaw(&cp))
    );
    for (s, tol) in [(1.0, 0.1), (2.0, 0.1), (6.0, 0.1), (6.0, 0.3)] {
        let mut c2 = cp.clone();
        let h = paso / s;
        let mut movs = Vec::new();
        for v in c2.vertices.iter_mut() {
            let (x, y) = (v.position.x, v.position.y);
            let (gx, gy) = ((x / h).round() * h, (y / h).round() * h);
            let d = ((gx - x).powi(2) + (gy - y).powi(2)).sqrt();
            if d <= tol {
                v.position.x = gx;
                v.position.y = gy;
                movs.push(d);
            }
        }
        let k = kaw(&c2);
        println!(
            "rejilla/{s} tol {tol}: movidos {} (mov {}) | Kawasaki DESPUES {} | >1e-9: {} >1e-3: {}",
            movs.len(),
            percentiles(movs.clone()),
            percentiles(k.clone()),
            k.iter().filter(|r| **r > 1e-9).count(),
            k.iter().filter(|r| **r > 1e-3).count()
        );
    }
}

/// ¿Pierde el import dibujo? Cada tramo crudo (sin gris ni contorno) se muestrea y se mira si
/// cada muestra cae sobre alguna crease del patron (deshecha la traslacion).
#[test]
#[ignore]
fn tramos_perdidos() {
    let Some(bytes) = pdf_bytes() else {
        println!("sin archivo");
        return;
    };
    let crudos = tramos_crudos(&bytes);
    let (mut minx, mut miny) = (f64::MAX, f64::MAX);
    for t in &crudos {
        for p in [t.a, t.b] {
            minx = minx.min(p.0);
            miny = miny.min(p.1);
        }
    }
    let crudo_pdf = formats::pdf_import::parse_pdf(&bytes).expect("pdf").cp;
    let (doc, _) = importado(&bytes);
    for (nombre, cp, off) in
        [("parse_pdf", &crudo_pdf, (0.0, 0.0)), ("documento", &doc, (minx, miny))]
    {
        let segs: Vec<((f64, f64), (f64, f64))> = cp
            .creases
            .iter()
            .map(|c| {
                let (p, q) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
                ((p.x + off.0, p.y + off.1), (q.x + off.0, q.y + off.1))
            })
            .collect();
        let mut perdidos = 0;
        for t in crudos.iter().filter(|t| {
            !t.clase.starts_with("cmyk(0,0,0,0.5)") && !t.clase.starts_with("cmyk(0,0,0,1)")
        }) {
            // Muestras cada 0,1 unidades desde 0,3 de cada punta (el curado mueve puntas < 0,2).
            let n = (largo(t) / 0.1) as usize;
            let sin: Vec<f64> = (0..=n)
                .map(|k| k as f64 / n.max(1) as f64)
                .filter(|s| s * largo(t) >= 0.3 && (1.0 - s) * largo(t) >= 0.3)
                .filter(|s| {
                    let m = (t.a.0 + s * (t.b.0 - t.a.0), t.a.1 + s * (t.b.1 - t.a.1));
                    segs.iter().map(|(a, b)| dist_seg(m, *a, *b)).fold(f64::MAX, f64::min) > 0.05
                })
                .collect();
            if !sin.is_empty() {
                perdidos += 1;
                println!(
                    "[{nombre}] SIN CUBRIR {:?} -> {:?} {} largo {:.2} (muestras sin crease: {sin:?})",
                    t.a,
                    t.b,
                    t.clase,
                    largo(t)
                );
            }
        }
        println!("[{nombre}] tramos crudos sin cubrir: {perdidos}");
    }
}

#[test]
#[ignore]
fn sonda_v64() {
    let Some(bytes) = pdf_bytes() else { return };
    let (doc, _) = importado(&bytes);
    for (i, c) in doc.creases.iter().enumerate() {
        let (p, q) = (doc.vertices[c.v0].position, doc.vertices[c.v1].position);
        let cerca =
            |x: f64, y: f64| ((p.x - x).hypot(p.y - y) < 1.5) || ((q.x - x).hypot(q.y - y) < 1.5);
        if cerca(84.853, 288.495) || cerca(67.884, 305.463) {
            println!(
                "c{i} v{}({:.3},{:.3}) -> v{}({:.3},{:.3}) {:?}",
                c.v0, p.x, p.y, c.v1, q.x, q.y, c.assignment
            );
        }
    }
}

/// ESTADO FINAL del dragon por el camino de la app: el import AVISA de que sus colores no son
/// monte/valle, y no hay figura (los defectos de dibujo del PDF siguen ahi: ver RESULTADO).
#[test]
#[ignore]
fn estado_final_del_dragon() {
    let Some(bytes) = pdf_bytes() else {
        println!("sin archivo");
        return;
    };
    let out = formats::pdf_import::parse_pdf(&bytes).expect("pdf");
    let aviso = out.notes.iter().find_map(|n| match n {
        formats::pdf_import::PdfNote::AssignmentNotMountainValley { degree_four, maekawa_ok } => {
            Some((*degree_four, *maekawa_ok))
        }
        _ => None,
    });
    println!("aviso de asignacion: {aviso:?}");
    let (cp, _) = importado(&bytes);
    let est = estrellas(&cp);
    let impares = est.iter().flatten().filter(|e| e.len() % 2 == 1).count();
    let req = figure_protocol::FigureRequest {
        protocol: figure_protocol::PROTOCOL,
        job: 1,
        cp: cp.clone(),
        work_cap: None,
        thickness: None,
    };
    let t0 = std::time::Instant::now();
    let rep = figure_protocol::run_job(&req, |_, _| {}, || true).expect("sin cancelar");
    let figura = matches!(rep.verdict, figure_protocol::FigureVerdict::Figure(_));
    let resumen = match &rep.verdict {
        figure_protocol::FigureVerdict::NotFlat { culprits } => {
            format!("NotFlat {}", culprits.len())
        }
        v => format!("{:?}", std::mem::discriminant(v)),
    };
    println!(
        "dragon: v={} c={} impares={impares} figura={figura} veredicto={resumen} ({:.1}s)",
        cp.vertices.len(),
        cp.creases.len(),
        t0.elapsed().as_secs_f64()
    );
    assert_eq!(aviso, Some((196, 0)), "el import dice que la asignacion no es del autor");
    assert_eq!((cp.vertices.len(), cp.creases.len(), impares), (324, 717, 10));
    assert!(!figura, "sin asignacion del autor y con 10 vertices impares no hay figura");
}

/// «Calcular montes y valles» sobre el dragon (todos los pliegues libres): que devuelve, y cuantos
/// vertices habria que reparar para que la busqueda pudiera empezar (los que ninguna asignacion
/// arregla: grado impar y Kawasaki), con su residuo frente al ruido de dibujo.
#[test]
#[ignore]
fn asignar_montes_y_valles_al_dragon() {
    let Some(bytes) = pdf_bytes() else {
        println!("sin archivo");
        return;
    };
    let (cp, _) = importado(&bytes);
    let free = vec![true; cp.creases.len()];
    let t0 = std::time::Instant::now();
    let req = figure_protocol::AssignRequest::new(1, cp.clone(), free);
    let rep = figure_protocol::run_assign(&req, |_, _| {}, || true).expect("sin cancelar");
    let ms = t0.elapsed().as_secs_f64() * 1e3;
    let figure_protocol::AssignVerdict::NotFlat { culprits } = &rep.verdict else {
        panic!("se esperaba NotFlat: {:?}", rep.verdict)
    };
    let mut por_causa: BTreeMap<String, usize> = BTreeMap::new();
    let mut puntos: Vec<[u64; 2]> = Vec::new();
    for c in culprits {
        *por_causa.entry(format!("{:?}", c.cause)).or_default() += 1;
        if let figure_protocol::CulpritGeom::Point(p) = c.geom {
            let k = [p[0].to_bits(), p[1].to_bits()];
            if !puntos.contains(&k) {
                puntos.push(k);
            }
        }
    }
    println!(
        "dragon asignar: {ms:.1} ms, unidades {} (sin busqueda), culpables {} en {} vertices: {por_causa:?}",
        rep.units,
        culprits.len(),
        puntos.len()
    );
    // Residuos de Kawasaki con TODO plegado (la causa no depende de monte/valle).
    let mut todo = cp.clone();
    for c in todo.creases.iter_mut().filter(|c| c.assignment.is_fold()) {
        c.assignment = CreaseAssignment::Mountain;
    }
    let d = engine::flat_diagnosis::diagnose_flat(
        &todo,
        &engine::flat_diagnosis::DiagnoseConfig::default(),
    );
    let mut residuos: Vec<f64> = Vec::new();
    let mut impares = 0;
    for i in &d.issues {
        if let engine::flat_diagnosis::FlatIssue::LocalFlatFold { kind, .. } = i {
            match kind {
                engine::flat_fold::FlatFoldViolationKind::Kawasaki { residual } => {
                    residuos.push(*residual)
                }
                engine::flat_fold::FlatFoldViolationKind::DegreeNotFoldable { .. } => impares += 1,
                _ => {}
            }
        }
    }
    let cuenta = |lo: f64| residuos.iter().filter(|&&r| r > lo).count();
    println!(
        "dragon: impares {impares}; Kawasaki > 1e-6: {}, > 1e-4: {}, > 1e-3: {}, > 1e-2: {}; a reparar para empezar: {}",
        cuenta(1e-6),
        cuenta(1e-4),
        cuenta(1e-3),
        cuenta(1e-2),
        impares + cuenta(1e-6)
    );
    assert_eq!(rep.units, 0, "con el dibujo roto no se busca");
}
