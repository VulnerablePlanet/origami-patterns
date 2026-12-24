//! «Reportar un problema»: el texto de un reporte y la dirección que abre el issue ya escrito.
//!
//! El editor NO envía nada: abre GitHub en el navegador con el texto puesto y es la persona quien
//! lo publica con su cuenta. Así no hay servidor, ni una clave dentro del programa que cualquiera
//! podría sacar. Lo que se publica es exactamente lo que se enseña antes, y se puede editar.
//!
//! Este archivo es la parte PURA; la ventana está en [`window`].

pub mod window;

/// Dónde se abren los issues.
const NEW_ISSUE: &str = "https://github.com/VulnerablePlanet/origami-patterns/issues/new";

/// Lo que reconoce el flujo del repositorio que pone la etiqueta (`report-label.yml`). La etiqueta
/// no puede ir en la dirección: GitHub responde 404 a quien no tiene permiso para ponerla.
pub const MARKER: &str = "<!-- origami-reporte -->";

/// Largo máximo de la dirección. Medido el 2026-12-24: con 6 000 GitHub responde (también al
/// pasar por la pantalla de entrada) y desde 7 000 falla.
pub const MAX_URL: usize = 6_000;

/// Lo que se sabe del equipo y de la sesión.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    pub version: String,
    pub system: String,
    pub gpu: Option<String>,
    pub screen: String,
    /// Cuántos trazos tiene el patrón abierto. Nunca su nombre ni su contenido.
    pub strokes: Option<usize>,
    /// El último aviso del editor.
    pub notice: Option<String>,
    /// El fallo que cerró la aplicación la última vez.
    pub crash: Option<String>,
}

impl Facts {
    /// Los datos técnicos, ya limpios, como se enseñan antes de enviar.
    pub fn text(&self) -> String {
        let mut lines =
            vec![format!("Versión: {}", self.version), format!("Sistema: {}", self.system)];
        let strokes = self.strokes.map(|n| n.to_string());
        for (label, value) in [
            ("Gráfica", self.gpu.as_ref()),
            ("Pantalla", Some(&self.screen)),
            ("Trazos del patrón", strokes.as_ref()),
            ("Último aviso", self.notice.as_ref()),
            ("Fallo anterior", self.crash.as_ref()),
        ] {
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                lines.push(format!("{label}: {value}"));
            }
        }
        redact(&lines.join("\n"))
    }
}

/// El reporte que se está escribiendo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub problem: String,
    pub steps: String,
    pub technical: String,
}

/// Lo que hay que abrir, y lo que hay que copiar si no cabe en la dirección.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing {
    pub url: String,
    pub copy: Option<String>,
}

impl Draft {
    pub fn is_ready(&self) -> bool {
        !self.problem.trim().is_empty()
    }

    /// La primera línea de lo que se cuenta, recortada.
    fn title(&self) -> String {
        let line = self.problem.trim().lines().next().unwrap_or_default();
        match line.char_indices().nth(80) {
            Some((cut, _)) => format!("{}…", line[..cut].trim_end()),
            None => line.to_string(),
        }
    }

    fn body(&self) -> String {
        let mut out = format!("### Qué ha pasado\n\n{}\n", self.problem.trim());
        if !self.steps.trim().is_empty() {
            out += &format!("\n### Cómo repetirlo\n\n{}\n", self.steps.trim());
        }
        if !self.technical.trim().is_empty() {
            // Unas comillas de bloque dentro cerrarían el nuestro.
            let technical = self.technical.trim().replace("```", "'''");
            out += &format!("\n### Datos técnicos\n\n```text\n{technical}\n```\n");
        }
        out + "\n" + MARKER
    }

    pub fn outgoing(&self) -> Outgoing {
        let (title, body) = (self.title(), self.body());
        let whole = issue_url(&title, &body);
        if whole.len() <= MAX_URL {
            return Outgoing { url: whole, copy: None };
        }
        let short =
            format!("Borra esta línea y pega aquí el reporte: ya está copiado.\n\n{MARKER}");
        Outgoing { url: issue_url(&title, &short), copy: Some(body) }
    }
}

fn issue_url(title: &str, body: &str) -> String {
    format!("{NEW_ISSUE}?title={}&body={}", encode(title), encode(body))
}

/// Codifica un valor de la dirección: solo quedan tal cual los caracteres sin significado en ella.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out += &format!("%{byte:02X}");
        }
    }
    out
}

/// Quita rutas, correos y claves. Es una red de seguridad, no la única: el texto se enseña antes.
pub fn redact(text: &str) -> String {
    text.lines().map(|line| redact_words(&redact_paths(line))).collect::<Vec<_>>().join("\n")
}

/// Dónde empieza una ruta absoluta, si la hay.
fn path_start(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let boundary = |i: usize| i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
    (0..bytes.len()).find(|&i| {
        let rest = &bytes[i..];
        let drive = rest.len() > 2
            && rest[0].is_ascii_alphabetic()
            && rest[1] == b':'
            && matches!(rest[2], b'\\' | b'/')
            && rest.get(3) != Some(&b'/');
        let network = rest.starts_with(b"\\\\");
        let unix =
            [&b"/home/"[..], b"/Users/", b"/root/", b"/tmp/", b"/var/", b"/mnt/", b"/media/"]
                .iter()
                .any(|root| rest.starts_with(root));
        boundary(i) && (drive || network || unix)
    })
}

/// Una ruta puede llevar espacios, así que se quita hasta una comilla o el final de la línea. De un
/// archivo de código se conserva el nombre y la línea: sin eso el fallo no se puede buscar.
fn redact_paths(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(start) = path_start(rest) {
        out += &rest[..start];
        let tail = &rest[start..];
        let end = tail.find(['"', '\'', '`', '»', '<', '>', '|']).unwrap_or(tail.len());
        let name = tail[..end].rsplit(['/', '\\']).next().unwrap_or_default();
        if name.contains(".rs:") {
            out += "[ruta]/";
            out += name;
        } else {
            out += "[ruta]";
        }
        rest = &tail[end..];
    }
    out + rest
}

fn redact_words(line: &str) -> String {
    let clean = |word: &str| {
        let (left, right) = word.split_once('@').unwrap_or_default();
        if !left.is_empty() && right.contains('.') {
            return "[correo]".to_string();
        }
        if word.split(|c: char| !c.is_ascii_alphanumeric() && !"-_".contains(c)).any(is_secret) {
            return "[clave]".to_string();
        }
        word.to_string()
    };
    line.split(' ').map(clean).collect::<Vec<_>>().join(" ")
}

/// Una clave: los prefijos conocidos, o una tira larga que mezcla letras y cifras.
fn is_secret(run: &str) -> bool {
    let known = ["sk-", "ghp_", "gho_", "github_pat_", "xoxb-", "AIza"];
    (run.len() >= 12 && known.iter().any(|p| run.starts_with(p)))
        || (run.len() >= 32
            && run.bytes().any(|b| b.is_ascii_digit())
            && run.bytes().any(|b| b.is_ascii_alphabetic()))
}

#[cfg(test)]
#[path = "report/tests.rs"]
mod tests;
