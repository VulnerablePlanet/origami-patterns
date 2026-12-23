//! Lo que el usuario adjunta: imágenes y patrones en texto.

use std::sync::Arc;

use base64::Engine;

/// La API de Anthropic admite 10 MB por imagen ya en base64.
const MAX_IMAGE: usize = 7 * 1024 * 1024;
/// Unos 40 mil tokens: más que eso no cabe en muchos modelos y es caro.
const MAX_TEXT: usize = 100 * 1024;
/// Por mensaje.
pub const MAX_FILES: usize = 8;

/// Lo que se puede elegir en el diálogo.
pub const EXTENSIONS: [&str; 13] =
    ["png", "jpg", "jpeg", "webp", "gif", "fold", "cp", "svg", "opx", "json", "txt", "md", "csv"];

/// Un archivo listo para mandar. Vive solo en memoria.
#[derive(Clone, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub(crate) content: Content,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Content {
    /// En base64.
    Image {
        media: &'static str,
        data: Arc<str>,
    },
    Text(Arc<str>),
}

impl std::fmt::Debug for Attachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Attachment({:?})", self.name)
    }
}

impl Attachment {
    /// El error es para enseñarlo, detrás del nombre.
    pub fn read(name: &str, bytes: &[u8]) -> Result<Attachment, String> {
        let ready = |content| Ok(Attachment { name: name.to_string(), content });
        if let Some(media) = image_type(bytes) {
            let clean = without_metadata(media, bytes);
            if clean.len() > MAX_IMAGE {
                return Err("pasa de 7 MB; redúcela o recórtala".into());
            }
            let data = base64::engine::general_purpose::STANDARD.encode(clean);
            return ready(Content::Image { media, data: data.into() });
        }
        let extension = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
        if extension == "pdf" {
            return Err("el chat no lee PDF; ábrelo con Archivo, «Importar patrón…»".into());
        }
        if !EXTENSIONS.contains(&extension.as_str()) {
            return Err("el chat admite imágenes, FOLD, CP, SVG, OPX y texto".into());
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "no es una imagen ni un texto que se pueda leer".to_string())?;
        if text.len() > MAX_TEXT {
            return Err(
                "pasa de 100 KB; ábrelo con Archivo, «Importar patrón…», y pregunta por él".into(),
            );
        }
        ready(Content::Text(text.trim_start_matches('\u{feff}').into()))
    }

    pub fn is_image(&self) -> bool {
        matches!(self.content, Content::Image { .. })
    }
}

fn image_type(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() > 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Quita lo que acompaña a la imagen sin ser la imagen: una foto del móvil lleva dentro DÓNDE se
/// hizo. Si el archivo no se entiende se deja como está, y ya lo rechazará el servicio.
fn without_metadata(media: &str, b: &[u8]) -> Vec<u8> {
    let clean = match media {
        "image/jpeg" => jpeg(b),
        "image/png" => png(b),
        "image/webp" => webp(b),
        _ => None,
    };
    clean.unwrap_or_else(|| b.to_vec())
}

fn jpeg(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = b.get(..2)?.to_vec();
    let mut at = 2;
    loop {
        let (mark, kind) = (*b.get(at)?, *b.get(at + 1)?);
        if mark != 0xff {
            return None;
        }
        // Empieza la imagen: el resto va tal cual.
        if kind == 0xda {
            out.extend_from_slice(&b[at..]);
            return Some(out);
        }
        let size = usize::from(u16::from_be_bytes([*b.get(at + 2)?, *b.get(at + 3)?]));
        let segment = b.get(at..at + 2 + size)?;
        // EXIF y XMP, IPTC y comentarios.
        if !matches!(kind, 0xe1 | 0xed | 0xfe) {
            out.extend_from_slice(segment);
        }
        at += segment.len();
    }
}

fn png(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = b.get(..8)?.to_vec();
    let mut at = 8;
    while at < b.len() {
        let size = u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize;
        let chunk = b.get(at..at.checked_add(size)?.checked_add(12)?)?;
        if !matches!(&chunk[4..8], b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt" | b"tIME") {
            out.extend_from_slice(chunk);
        }
        at += chunk.len();
    }
    Some(out)
}

fn webp(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = b.get(..12)?.to_vec();
    let mut at = 12;
    while at < b.len() {
        let size = u32::from_le_bytes(b.get(at + 4..at + 8)?.try_into().ok()?) as usize;
        let end = at.checked_add(8)?.checked_add(size)?.checked_add(size % 2)?;
        let chunk = b.get(at..end)?;
        if !matches!(&chunk[..4], b"EXIF" | b"XMP ") {
            let start = out.len();
            out.extend_from_slice(chunk);
            // La cabecera dice que hay EXIF (8) y XMP (4), y ya no hay.
            if chunk.starts_with(b"VP8X") {
                *out.get_mut(start + 8)? &= !0b1100;
            }
        }
        at = end;
    }
    let size = u32::try_from(out.len() - 8).ok()?;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(b: &[u8], what: &[u8]) -> bool {
        b.windows(what.len()).any(|w| w == what)
    }

    /// GARANTIZA que el sitio donde se hizo la foto no sale del equipo, y que la imagen sí.
    #[test]
    fn las_imagenes_salen_sin_sus_datos_ocultos() {
        let segment = |kind: u8, body: &[u8]| {
            let mut s = vec![0xff, kind];
            s.extend((body.len() as u16 + 2).to_be_bytes());
            s.extend(body);
            s
        };
        let photo = [
            vec![0xff, 0xd8],
            segment(0xe1, b"Exif GPS"),
            segment(0xdb, b"tabla"),
            segment(0xda, b"s"),
            b"pixeles".to_vec(),
        ]
        .concat();
        let clean = without_metadata("image/jpeg", &photo);
        assert!(!has(&clean, b"GPS") && has(&clean, b"tabla") && clean.ends_with(b"pixeles"));

        let chunk = |kind: &[u8], body: &[u8]| {
            [&(body.len() as u32).to_be_bytes()[..], kind, body, b"crc!"].concat()
        };
        let shot =
            [&b"\x89PNG\r\n\x1a\n"[..], &chunk(b"eXIf", b"GPS"), &chunk(b"IDAT", b"pix")].concat();
        let clean = without_metadata("image/png", &shot);
        assert!(!has(&clean, b"GPS") && has(&clean, b"IDATpix"));

        let part = |kind: &[u8], body: &[u8]| {
            [kind, &(body.len() as u32).to_le_bytes()[..], body].concat()
        };
        let mut web =
            [&b"RIFF\0\0\0\0WEBP"[..], &part(b"VP8X", &[0b1100, 0]), &part(b"VP8 ", b"pi")]
                .concat();
        web.extend(part(b"EXIF", b"GPS!"));
        let clean = without_metadata("image/webp", &web);
        assert!(!has(&clean, b"GPS") && has(&clean, b"VP8 "));
        assert_eq!(clean[20], 0);
        assert_eq!(clean[4] as usize, clean.len() - 8);
        // Uno cortado no rompe nada.
        assert_eq!(without_metadata("image/jpeg", &photo[..9]), photo[..9]);
    }

    /// GARANTIZA que se decide por el contenido y que lo que no se admite dice qué hacer.
    #[test]
    fn se_admiten_imagenes_y_patrones_y_lo_demas_se_explica() {
        assert!(Attachment::read("foto.txt", b"\x89PNG\r\n\x1a\n").unwrap().is_image());
        assert!(!Attachment::read("a.FOLD", b"{}").unwrap().is_image());
        assert!(Attachment::read("a.pdf", b"%PDF").unwrap_err().contains("Importar"));
        assert!(Attachment::read("a.exe", b"MZ").is_err());
        assert!(Attachment::read("a.cp", &[0xff, 0xfe, 0]).is_err());
        assert!(Attachment::read("a.cp", &vec![b'1'; MAX_TEXT + 1]).is_err());
        assert!(Attachment::read("a.gif", &[&b"GIF89a"[..], &vec![0; MAX_IMAGE]].concat()).is_err());
    }
}
