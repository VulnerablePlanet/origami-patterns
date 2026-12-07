//! Guardas del ADR-0016 y de lo que supera (change `actualizacion-automatica`, 6.1).
//!
//! Un ADR que supera a otro no sirve si el superado sigue diciendo que manda: quien lea solo el
//! ADR-0014 o el ADR-0015 creeria vigente la consulta a `api.github.com` o la ausencia de firma.
//! Estas guardas exigen el ADR nuevo, que cada uno de los dos viejos lo enlace desde su cabecera y
//! que el nuevo siga nombrando lo que no puede faltar. Cada regla se prueba por MUTACION.

use std::fs;

use super::repo_root;

const ADR_0016: &str = "docs/adr/0016-actualizacion-desde-la-app.md";
const SUPERADOS: [&str; 2] =
    ["docs/adr/0014-distribucion-de-escritorio.md", "docs/adr/0015-ci-y-releases-en-github.md"];
/// La marca, tal como queda tras `plano`: con el enlace al archivo del ADR nuevo.
const MARCA: &str = "Superado en parte por [ADR-0016](0016-actualizacion-desde-la-app.md)";

/// Lo que el ADR-0016 debe decir. Cada par es (que es, fragmento exacto en el texto plano).
const OBLIGATORIO: [(&str, &str); 24] = [
    ("titulo", "# ADR-0016 — Actualización desde la app"),
    ("decision 1", "D1 — "),
    ("decision 13", "D13 — "),
    ("clave principal", "AF05B142A5A6D8FB"),
    ("clave de reserva", "6B836BABA0B8FACB"),
    ("reserva sustituida", "B2FAB7F68D6C076D"),
    ("Enforce HTTPS", "Enforce HTTPS"),
    ("regla del repo updates", "un repositorio llamado `updates`"),
    ("rama gh-pages", "`gh-pages`"),
    ("CRLF de minisign", "CRLF"),
    ("direcciones de un borrador", "untagged-"),
    ("rerun --failed", "gh run rerun --failed"),
    ("artefacto de 7 dias", "`signatures`"),
    ("AppImage fijado", "AppImage"),
    ("NSIS fijado", "NSIS"),
    // Partido para que este archivo no contenga lo que otra guarda busca en `client/src`.
    ("literal de prueba", concat!("ORIGAMI_UPDATE_", "TEST_")),
    ("v0.1.0 solo con el actualizador", "`v0.1.0` sale solo con la actualización automática"),
    ("supera la 0.8", "0.8"),
    ("supera los puntos 6 y 7", "puntos 6 y 7"),
    ("supera las etapas 2 y 3", "etapas 2 y 3"),
    ("firma de codigo", "Sin firma de código"),
    ("topes", "128 MiB"),
    ("manifiesto", "latest.json"),
    ("lo que el ensayo no cubre", "NO cubre"),
];

/// El texto con los `*` fuera y toda secuencia de espacios (incluidos los saltos de linea, LF o
/// CRLF) reducida a uno: un ADR se parte en lineas donde sea y las marcas llevan negrita.
fn plano(texto: &str) -> String {
    texto.replace('*', "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// El texto de un ADR, tras comprobar que el archivo existe (un fallo es de aserciones, no de E/S).
fn leer_adr(rel: &str) -> String {
    let ruta = repo_root().join(rel);
    assert!(ruta.is_file(), "falta {rel}: el cambio `actualizacion-automatica` lo exige (6.2)");
    fs::read_to_string(&ruta).unwrap_or_else(|e| panic!("no se pudo leer {rel}: {e}"))
}

/// Las reglas del ADR nuevo: lo obligatorio, sin direcciones de correo y sin ningun secreto.
fn adr_0016_cumple(texto: &str) -> Result<(), String> {
    let p = plano(texto);
    for (que, fragmento) in OBLIGATORIO {
        if !p.contains(fragmento) {
            return Err(format!("el ADR-0016 no menciona {que} (`{fragmento}`)"));
        }
    }
    if let Some(palabra) = p.split_whitespace().find(|w| w.contains('@')) {
        return Err(format!("el ADR-0016 lleva una direccion o mencion (`{palabra}`)"));
    }
    if p.contains("untrusted comment: minisign encrypted secret key") {
        return Err("el ADR-0016 lleva el texto de una clave secreta".into());
    }
    Ok(())
}

/// La cabecera de un ADR superado: la marca con el enlace, DENTRO de la linea `Estado`.
fn marca_cumple(texto: &str) -> Result<(), String> {
    let p = plano(texto);
    let estado = p.find("- Estado:").ok_or("no tiene la linea `- Estado:`")?;
    let contexto = p.find("- Contexto:").ok_or("no tiene la linea `- Contexto:`")?;
    let cabecera = &p[estado..contexto];
    if cabecera.contains(MARCA) {
        Ok(())
    } else {
        Err(format!("la cabecera `Estado` no dice «{MARCA}»"))
    }
}

/// Copia de `texto` con TODAS las apariciones de `from` sustituidas por `to` (una mutacion que deja
/// una aparicion en pie no prueba nada); falla si no hay ninguna, para que una mutacion que no
/// cambia nada no pase por un test que «detecta».
fn muta(texto: &str, from: &str, to: &str) -> String {
    assert!(texto.contains(from), "la mutacion no aplica: `{from}` no esta en el texto");
    texto.replace(from, to)
}

#[test]
fn el_adr_0016_existe_y_dice_lo_que_no_puede_faltar() {
    let texto = leer_adr(ADR_0016);
    if let Err(e) = adr_0016_cumple(&texto) {
        panic!("{e}");
    }
}

#[test]
fn adr_0014_y_adr_0015_se_declaran_superados_en_parte_por_el_0016() {
    for rel in SUPERADOS {
        let texto = leer_adr(rel);
        assert_eq!(marca_cumple(&texto), Ok(()), "{rel}");
    }
}

#[test]
fn la_guarda_del_adr_0016_detecta_cada_regla_rota() {
    let texto = leer_adr(ADR_0016);
    // Una mutacion por cada obligacion: el fragmento exacto, cambiado por otra cosa.
    for (que, fragmento) in OBLIGATORIO {
        let p = plano(&texto);
        let roto = muta(&p, fragmento, "XXXX");
        let r = adr_0016_cumple(&roto);
        assert!(r.is_err(), "no detecta que falte {que}: {r:?}");
    }
    let con_correo = format!("{texto}\nescribe a alguien@ejemplo.org\n");
    assert!(adr_0016_cumple(&con_correo).is_err(), "no detecta una direccion de correo");
    let con_secreto = format!("{texto}\nuntrusted comment: minisign encrypted secret key\n");
    assert!(adr_0016_cumple(&con_secreto).is_err(), "no detecta una clave secreta");
}

#[test]
fn la_guarda_de_la_marca_detecta_cada_forma_de_romperla() {
    for rel in SUPERADOS {
        let texto = leer_adr(rel);
        let p = plano(&texto);
        let mutaciones = [
            // Otro ADR en lugar del 0016.
            muta(&p, MARCA, "Superado en parte por [ADR-0015](0016-actualizacion-desde-la-app.md)"),
            // El enlace apunta a otro archivo.
            muta(&p, "(0016-actualizacion-desde-la-app.md)", "(0016.md)"),
            // La marca sin el «en parte».
            muta(&p, MARCA, "Superado por [ADR-0016](0016-actualizacion-desde-la-app.md)"),
            // La marca fuera de la cabecera: tras `Contexto`.
            muta(&muta(&p, MARCA, "XXXX"), "- Contexto:", &format!("- Contexto: {MARCA}")),
        ];
        for (i, roto) in mutaciones.iter().enumerate() {
            let r = marca_cumple(roto);
            assert!(r.is_err(), "{rel}: la mutacion {i} no se detecta: {r:?}");
        }
        // Y sin la linea `Estado`, la guarda no da nada por bueno.
        assert!(marca_cumple(&muta(&p, "- Estado:", "- Situacion:")).is_err(), "{rel}: sin Estado");
    }
}
