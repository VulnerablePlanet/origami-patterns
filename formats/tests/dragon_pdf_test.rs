//! MEDIDA del `dragon_drop_cp.pdf` de Lang (archivo LOCAL del usuario; nunca sale de la maquina).
//! Todo `#[ignore]`: si el archivo no esta, el test lo dice y no falla.
//!
//! Variable: `ORIGAMI_IMG_DIR` (carpeta con `dragon_drop_cp.pdf`).

use std::io::Read;
use std::path::PathBuf;

fn pdf_path() -> PathBuf {
    std::env::var_os("ORIGAMI_IMG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\sergi\OneDrive\Pictures\origami"))
        .join("dragon_drop_cp.pdf")
}

fn find(h: &[u8], n: &[u8], from: usize) -> Option<usize> {
    if from >= h.len() {
        return None;
    }
    h[from..].windows(n.len()).position(|w| w == n).map(|p| p + from)
}

/// Vuelca los content streams descomprimidos a `DRAGON_DUMP` (fuera del repo).
#[test]
#[ignore]
fn volcar_streams() {
    let Ok(bytes) = std::fs::read(pdf_path()) else {
        println!("sin archivo");
        return;
    };
    let out = std::env::var("DRAGON_DUMP").expect("DRAGON_DUMP");
    let mut texto = String::new();
    let mut i = 0;
    let mut k = 0;
    while let Some(p) = find(&bytes, b"stream", i) {
        let mut s = p + 6;
        if bytes.get(s) == Some(&b'\r') {
            s += 1;
        }
        if bytes.get(s) == Some(&b'\n') {
            s += 1;
        }
        let Some(e) = find(&bytes, b"endstream", s) else { break };
        let raw = &bytes[s..e];
        let mut inf = Vec::new();
        let ok = flate2::read::ZlibDecoder::new(raw).read_to_end(&mut inf).is_ok();
        texto.push_str(&format!("=== stream {k} inflado={ok} bytes={}\n", raw.len()));
        texto.push_str(&String::from_utf8_lossy(if ok { &inf } else { raw }));
        texto.push('\n');
        i = e + 9;
        k += 1;
    }
    // Lo que no es stream (diccionarios, metadatos).
    texto.push_str("=== fuera de streams\n");
    let mut j = 0;
    let mut fuera = Vec::new();
    while let Some(p) = find(&bytes, b"stream", j) {
        fuera.extend_from_slice(&bytes[j..p]);
        let Some(e) = find(&bytes, b"endstream", p + 6) else { break };
        j = e + 9;
    }
    fuera.extend_from_slice(&bytes[j.min(bytes.len())..]);
    texto.push_str(&String::from_utf8_lossy(&fuera));
    std::fs::write(out, texto).unwrap();
}
