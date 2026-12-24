use super::*;

fn draft(problem: &str) -> Draft {
    Draft { problem: problem.into(), ..default() }
}

fn default() -> Draft {
    Draft::default()
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < bytes.len() {
        if bytes[i] == b'%' {
            out.push(u8::from_str_radix(&text[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

/// GARANTIZA: en los datos técnicos no viajan carpetas personales, correos ni claves.
#[test]
fn lo_personal_no_sale_en_los_datos() {
    let facts = Facts {
        version: "0.3.0".into(),
        system: "windows x86_64".into(),
        screen: "Patrón 2D".into(),
        notice: Some(
            "no se pudo abrir «C:\\Users\\ana\\Mis patrones\\regalo.origami» (ana@correo.es)"
                .into(),
        ),
        crash: Some(
            "clave sk-ant-abcdef123456 en /home/ana/regalo de luis.origami\n\
             token=0123456789abcdef0123456789abcdef en \\\\servidor\\ana\\x"
                .into(),
        ),
        ..Facts::default()
    };
    let text = facts.text();
    for secret in ["Ana", "ana", "regalo", "luis", "correo.es", "sk-ant", "0123456789", "servidor"]
    {
        assert!(!text.contains(secret), "«{secret}» sale en:\n{text}");
    }
    assert!(text.contains("0.3.0") && text.contains("no se pudo abrir «[ruta]»"), "{text}");
}

/// GARANTIZA: del sitio del fallo queda lo que sirve para encontrarlo.
#[test]
fn el_sitio_del_fallo_se_conserva() {
    assert_eq!(redact("en client/src/app.rs:12:5"), "en client/src/app.rs:12:5");
    assert_eq!(
        redact("en /home/ana/.cargo/registry/src/bevy_ecs/src/world.rs:9:1"),
        "en [ruta]/world.rs:9:1"
    );
    assert_eq!(redact("mira https://github.com/a/b"), "mira https://github.com/a/b");
}

/// GARANTIZA: lo que llega a GitHub es letra por letra lo que se enseñó, con su marca.
#[test]
fn la_direccion_lleva_el_reporte_entero() {
    let mut d = draft("La barra se para & no sigue #1\ncon más detalle");
    d.steps = "1. Abrir\n2. Plegar 100 %".into();
    d.technical = "Versión: 0.3.0\n```".into();
    let out = d.outgoing();
    assert_eq!(out.copy, None);
    let query = out.url.strip_prefix(&format!("{NEW_ISSUE}?title=")).expect("nuestro repositorio");
    let (title, body) = query.split_once("&body=").unwrap();
    assert_eq!(decode(title), "La barra se para & no sigue #1");
    let body = decode(body);
    assert_eq!(body, d.body());
    assert!(body.contains("2. Plegar 100 %") && body.ends_with(MARKER));
    assert_eq!(body.matches("```").count(), 2, "un solo bloque");
    // Pedir la etiqueta daría un 404 a quien no es del repositorio.
    assert!(!out.url.contains("labels="));
}

/// GARANTIZA: un texto que no cabe se copia entero y la dirección sigue siendo válida.
#[test]
fn un_reporte_largo_se_copia_en_vez_de_perderse() {
    let mut d = draft(&"ñ".repeat(300));
    d.steps = "😀".repeat(2_000);
    let out = d.outgoing();
    assert!(out.url.len() <= MAX_URL);
    assert_eq!(out.copy, Some(d.body()));
    assert!(decode(&out.url).contains(MARKER));
}

#[test]
fn sin_contar_nada_no_se_puede_enviar() {
    assert!(!draft(" \n").is_ready());
    assert!(draft("falla").is_ready());
}

/// GARANTIZA: el flujo que etiqueta busca la misma marca que escribe el editor, y el texto del
/// issue (que escribe cualquiera) no llega a ninguna orden.
#[test]
fn el_flujo_reconoce_la_marca_del_editor() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../.github/workflows/report-label.yml");
    let flow = std::fs::read_to_string(path).unwrap();
    assert!(flow.contains(&format!("if: contains(github.event.issue.body, '{MARKER}')")));
    assert_eq!(flow.matches("issue.body").count(), 1);
    assert!(!flow.contains("issue.title") && !flow.contains("checkout@"));
}
