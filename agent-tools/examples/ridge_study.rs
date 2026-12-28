use agent_tools::{compute::*, figure::*, fold::*, picture};
use editor_core::document::EditorDocument;
use serde_json::{from_value, json, Value};
use std::time::{Duration, Instant};
fn beast(head: usize, body: usize, tailn: usize, leg: usize, trunk: usize, tail: usize) -> Value {
    let mut p = vec![
        json!({"name":"head","length":head}),
        json!({"name":"front leg","length":leg,"pair":true}),
    ];
    let mut from = "body".to_string();
    let mut r = 0;
    let mut chain = |p: &mut Vec<Value>, from: &mut String, name: &str, len: usize, k: usize| {
        for i in 0..=k {
            let base = if k == 0 { len } else { ((len - 2) / k).max(1) };
            let l = if i == k { len - base * k } else { base };
            let n = if i == k { name.to_string() } else { format!("{name} {i}") };
            p.push(json!({"name":n,"from":from.clone(),"length":l}));
            *from = n.clone();
            if i < k {
                r += 1;
                p.push(json!({"name":format!("ridge {r}"),"from":n,"length":1}));
            }
        }
    };
    chain(&mut p, &mut from, "hips", body, trunk);
    p.push(json!({"name":"hind leg","from":"hips","length":leg,"pair":true}));
    chain(&mut p, &mut from, "tail", tailn, tail);
    json!(p)
}
fn main() {
    let dir = std::env::args().nth(1).unwrap();
    let dir = &dir;
    std::thread::scope(|s| {
        for (name, h, b, t, l, r, q, w) in
            [("coco", 3, 4, 6, 2, 0, 0, 3.0), ("coco largo", 3, 6, 10, 2, 0, 0, 3.0)]
        {
            s.spawn(move || {
        let clock = Instant::now(); let going = || clock.elapsed() < Duration::from_secs(55);
        let req: FigureRequest = from_value(json!({"parts": beast(h,b,t,l,r,q), "body_width": w})).unwrap(); let tag = format!("{name} {r}+{q} ancho {w}");
        let (doc, m) = match design_from_tree(&EditorDocument::new(4.0, 8).unwrap(), &req, going) { Ok(x) => x, Err(e) => { println!("{tag}: {} {:.1}s", e.message, clock.elapsed().as_secs_f64()); return; } };
        let mut out = format!("== {tag}: rejilla {} capas {:?} lineas {} {:.1}s\n", m.grid, m.most_layers, doc.elements().len(), clock.elapsed().as_secs_f64());
        let look = |doc: &EditorDocument, what: &str, out: &mut String| for from in ["front", "back"] {
            let Ok(f) = read_figure(doc, &from_value(json!({"from": from})).unwrap(), going) else { *out += "sin tiempo\n"; return };
            if from == "front" { *out += &format!(" {what}: max {} cortes {:?}\n", f.most_layers, f.slices.iter().map(|s| (s.least_layers, s.most_layers)).collect::<Vec<_>>()); }
            if let Ok(p) = picture::picture(doc, &from_value(json!({"what":"folded","from":from})).unwrap(), going) { std::fs::write(format!("{dir}/r_{name}_{r}_{q}_{w}_{what}_{from}.png"), &p.png).unwrap(); }
        };
        look(&doc, "base", &mut out);
        let f = read_figure(&doc, &Default::default(), going).unwrap(); let fig = f.figure; let u = 4.0 / m.grid as f64;
        // Hasta dónde llega el lomo (lo que se ve en el centro) y las puntas.
        let mid = f.visible.iter().filter(|v| v.region.min.x < 1.99 && v.region.max.x > 2.01); let (lo, hi) = mid.fold((9.0f64, -9.0f64), |(a, b), v| (a.min(v.region.min.y), b.max(v.region.max.y)));
        out += &format!(" lomo {:.1}..{:.1} figura {:.1}..{:.1} (unidades); sobra arriba {:.1} abajo {:.1}\n puntas {:?}\n", lo/u, hi/u, fig.min.y/u, fig.max.y/u, (fig.max.y-hi)/u, (lo-fig.min.y)/u, f.tips.iter().map(|t| format!("{} {:.1}", t.name, t.at.y/u)).collect::<Vec<_>>());
        for (y, to) in [(hi, 9.0), (lo, -9.0)] { if (y - fig.max.y).abs() < 1.01 * u && to > 0.0 || (y - fig.min.y).abs() < 1.01 * u && to < 0.0 { continue; }
            for dir in ["back"] { let t0 = Instant::now();
                let v = json!([{"line":{"type":"through","a":{"x":0,"y":y},"b":{"x":4,"y":y},"moves":{"x":2,"y":to}},"pieces":"all","direction":dir}]);
                match fold_figure(&doc, &from_value::<Vec<FoldStep>>(v).unwrap(), || t0.elapsed() < Duration::from_secs(12)) { Ok((d2, s)) => { out += &format!(" recoger {dir}: {} trozos, capas {} {:.1}s\n", s.steps[0].moved, s.most_layers, t0.elapsed().as_secs_f64()); if false { look(&d2, &format!("recogida_{dir}"), &mut out); } } Err(e) => out += &format!(" recoger {dir}: {}\n", e.message.chars().take(140).collect::<String>()) } } }
        if r + q == 0 { let (a, b) = (lo + 1.2 * u, hi - 1.2 * u);
            for n in [2usize, 4, 5] { for k in [0.2, 0.3] { let p = (b - a) / (n as f64 + 1.0); let d = k * p; let mut v = vec![];
                for i in 0..n { let y = b - p * i as f64 + 0.0137 * u; let l = |y: f64, to: f64| json!({"type":"through","a":{"x":0,"y":y},"b":{"x":4,"y":y},"moves":{"x":2,"y":to}});
                    v.push(json!({"line": l(y, -9.0),"pieces":"all","direction":"front"})); v.push(json!({"line": l(y + d, 9.0),"pieces":"last","direction":"front"})); }
                let t0 = Instant::now(); match fold_figure(&doc, &from_value::<Vec<FoldStep>>(json!(v)).unwrap(), || t0.elapsed() < Duration::from_secs(20)) { Ok((_, s)) => out += &format!(" HOY {n} filas de {:.2}: capas {} {:.1}s\n", d/u, s.most_layers, t0.elapsed().as_secs_f64()), Err(e) => out += &format!(" HOY {n} filas de {:.2}: {}\n", d/u, e.message.chars().take(160).collect::<String>()) } } } }
        println!("{out}");
    });
        }
    });
}
