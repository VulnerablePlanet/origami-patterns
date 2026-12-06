//! Guardas del DESINSTALADOR de la plantilla NSIS (change `correcciones-v0-1-1`, P5).
//!
//! 1. `APP_UNASSOCIATE` (la macro de `FileAssociation.nsh`) restaura el `_backup` del valor
//!    predeterminado de la extension sin mirar de quien es: tras reinstalar, el `_backup` ya
//!    apunta a NUESTRA clase y desinstalar la dejaba como predeterminada de `.origami`. El
//!    desinstalador lleva su propia logica: «propio o vacio => borrar; ajeno => devolverlo».
//! 2. En modo pasivo (`/P`) el instalador salta sus paginas y avisa de `$PassiveMode`; el
//!    desinstalador no leia `/P` en `un.onInit`, asi que mostraba la confirmacion y el aviso de
//!    «la aplicacion esta abierta» aunque se lo hubiera lanzado el actualizador.
//!
//! La sintaxis NSIS solo la valida `makensis` al empaquetar (ensayo `workflow_dispatch` de
//! `release.yml`, tarea Z.2); aqui se vigila la FORMA, con funciones puras que se prueban contra la
//! plantilla real y contra copias mutadas.

use super::{lf, nsis_code_lines, read, NSIS_TEMPLATE};

/// Una linea de codigo con los espacios colapsados (la plantilla alinea con dos espacios).
fn colapsa(linea: &str) -> String {
    linea.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lineas de codigo entre `Function <nombre>` y su `FunctionEnd`.
fn cuerpo_de_funcion<'a>(code: &[&'a str], nombre: &str) -> Result<Vec<&'a str>, String> {
    let cabecera = format!("Function {nombre}");
    let ini = code
        .iter()
        .position(|l| *l == cabecera)
        .ok_or_else(|| format!("la plantilla no declara `{cabecera}`"))?;
    let fin = code[ini..]
        .iter()
        .position(|l| *l == "FunctionEnd")
        .ok_or_else(|| format!("`{cabecera}` no termina en `FunctionEnd`"))?;
    Ok(code[ini + 1..ini + fin].to_vec())
}

/// El desinstalador no usa `APP_UNASSOCIATE` y devuelve el predeterminado solo si NO es nuestro.
pub(super) fn desasocia_sin_macro(text: &str) -> Result<(), String> {
    let code = nsis_code_lines(text);
    if let Some(l) = code.iter().find(|l| l.starts_with("!insertmacro APP_UNASSOCIATE")) {
        return Err(format!("el desinstalador sigue usando la macro que envenena: `{l}`"));
    }
    // (que, linea, veces): el predeterminado propio o vacio se borra en DOS sitios (el `_backup`
    // vacio o nuestro, y la extension sin predeterminado), y quitar uno solo debe romper la guarda.
    let necesarias = [
        (
            "la lectura del `_backup` de la extension",
            r#"ReadRegStr $R6 SHCTX "Software\Classes\.{{ext}}" "{{or association.name ext}}_backup""#,
            1,
        ),
        (
            "el `_backup` que apunta a nuestra clase cuenta como vacio",
            r#"${OrIf} $R6 == "{{or association.name ext}}""#,
            1,
        ),
        ("la extension sin predeterminado (vacia) tambien se limpia", r#"${ElseIf} $R7 == """#, 1),
        (
            "borrar el predeterminado propio o vacio",
            r#"DeleteRegValue SHCTX "Software\Classes\.{{ext}}" """#,
            2,
        ),
        (
            "devolver el predeterminado ajeno",
            r#"WriteRegStr SHCTX "Software\Classes\.{{ext}}" "" "$R6""#,
            1,
        ),
    ];
    for (que, linea, veces) in necesarias {
        let hay = code.iter().filter(|l| colapsa(l) == linea).count();
        if hay < veces {
            return Err(format!("falta {que} ({hay} de {veces}): `{linea}`"));
        }
    }
    Ok(())
}

/// El desinstalador lee `/P` y se salta la confirmacion en modo pasivo.
pub(super) fn desinstalador_pasivo(text: &str) -> Result<(), String> {
    let code = nsis_code_lines(text);
    let init = cuerpo_de_funcion(&code, "un.onInit")?;
    let init: Vec<String> = init.iter().map(|l| colapsa(l)).collect();
    for linea in [r#"${GetOptions} $CMDLINE "/P" $PassiveMode"#, "StrCpy $PassiveMode 1"] {
        if !init.iter().any(|l| l == linea) {
            return Err(format!("`un.onInit` no contiene `{linea}`"));
        }
    }
    let confirma = code
        .iter()
        .position(|l| *l == "!insertmacro MUI_UNPAGE_CONFIRM")
        .ok_or("la plantilla no inserta `MUI_UNPAGE_CONFIRM`")?;
    let esperada = "!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive";
    if confirma == 0 || colapsa(code[confirma - 1]) != esperada {
        return Err(format!(
            "la linea de codigo anterior a `MUI_UNPAGE_CONFIRM` no es `{esperada}`"
        ));
    }
    let salto: Vec<String> =
        cuerpo_de_funcion(&code, "un.SkipIfPassive")?.iter().map(|l| colapsa(l)).collect();
    if !salto.iter().any(|l| l == "${IfThen} $PassiveMode == 1 ${|} Abort ${|}") {
        return Err("`un.SkipIfPassive` no aborta la pagina cuando `$PassiveMode == 1`".into());
    }
    Ok(())
}

/// Copia de `text` con la primera aparicion de `from` cambiada por `to`; falla si no esta (una
/// mutacion que no cambia nada probaria que la guarda pasa, no que detecta).
fn muta(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "la mutacion no aplica: `{from}` no esta en la plantilla");
    text.replacen(from, to, 1)
}

/// Como `muta`, pero solo a partir de la primera aparicion de `ancla`.
fn muta_tras(text: &str, ancla: &str, from: &str, to: &str) -> String {
    let i = text.find(ancla).unwrap_or_else(|| panic!("la plantilla no contiene `{ancla}`"));
    format!("{}{}", &text[..i], muta(&text[i..], from, to))
}

#[test]
fn nsis_desasocia_sin_macro() {
    desasocia_sin_macro(&read(NSIS_TEMPLATE)).unwrap_or_else(|e| panic!("{NSIS_TEMPLATE}: {e}"));
}

#[test]
fn nsis_desinstalador_pasivo() {
    desinstalador_pasivo(&read(NSIS_TEMPLATE)).unwrap_or_else(|e| panic!("{NSIS_TEMPLATE}: {e}"));
}

#[test]
fn mutacion_volver_a_la_macro_o_quitar_una_pieza_rompe_la_guarda_de_desasociar() {
    let t = lf(&read(NSIS_TEMPLATE));
    let macro_vieja = muta(
        &t,
        r#"ReadRegStr $R7 SHCTX "Software\Classes\.{{ext}}" """#,
        "!insertmacro APP_UNASSOCIATE \"{{ext}}\" \"{{or association.name ext}}\"\n      ReadRegStr $R7 SHCTX \"Software\\Classes\\.{{ext}}\" \"\"",
    );
    assert!(desasocia_sin_macro(&macro_vieja).is_err());
    for pieza in [
        r#"ReadRegStr $R6 SHCTX "Software\Classes\.{{ext}}" "{{or association.name ext}}_backup""#,
        r#"${OrIf} $R6 == "{{or association.name ext}}""#,
        r#"${ElseIf} $R7 == """#,
        r#"DeleteRegValue SHCTX "Software\Classes\.{{ext}}" """#,
        r#"WriteRegStr SHCTX "Software\Classes\.{{ext}}" "" "$R6""#,
    ] {
        let sin = muta(&t, pieza, "; mutada");
        assert!(desasocia_sin_macro(&sin).is_err(), "sin `{pieza}` la guarda debe fallar");
    }
}

#[test]
fn mutacion_quitar_una_pieza_del_modo_pasivo_rompe_la_guarda_del_desinstalador() {
    let t = lf(&read(NSIS_TEMPLATE));
    let mutadas = [
        // un.onInit lee otra opcion, o no activa el modo
        muta_tras(&t, "Function un.onInit", r#""/P" $PassiveMode"#, r#""/X" $PassiveMode"#),
        muta_tras(&t, "Function un.onInit", "StrCpy $PassiveMode 1", "StrCpy $PassiveMode 0"),
        // el define desaparece
        muta(
            &t,
            "!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive
",
            "",
        ),
        // la funcion desaparece
        muta(&t, "Function un.SkipIfPassive", "Function un.OtraCosa"),
        // el define se mueve detras de la pagina
        muta(
            &t,
            "!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive
!insertmacro MUI_UNPAGE_CONFIRM",
            "!insertmacro MUI_UNPAGE_CONFIRM
!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive",
        ),
        // la funcion existe pero ya no aborta
        muta_tras(&t, "Function un.SkipIfPassive", "Abort", "Nop"),
    ];
    for (i, m) in mutadas.iter().enumerate() {
        assert!(desinstalador_pasivo(m).is_err(), "la mutacion {i} debe romper la guarda");
    }
}
