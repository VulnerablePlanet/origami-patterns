//! Los comandos que se escriben con «/»: atajos del chat y encargos hechos para este editor.

/// Lo que hace un comando.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    New,
    Model,
    Attach,
    Retry,
    Settings,
    /// Se manda esto al modelo. Con `{}`, lo que se escriba detrás.
    Say(&'static str),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Slash {
    pub name: &'static str,
    /// Lo que va detrás.
    pub arg: &'static str,
    pub help: &'static str,
    pub act: Act,
}

const fn slash(name: &'static str, arg: &'static str, help: &'static str, act: Act) -> Slash {
    Slash { name, arg, help, act }
}

/// Lo que se le pide al modelo con la imagen de la pestaña Árbol.
pub const SKELETON: &str =
    "Mira la figura de la imagen y dibuja su esqueleto, con cada articulación \
     sobre su sitio en la imagen. No crees el patrón todavía: antes lo corrijo yo. Dime qué puntas \
     has puesto y qué no has visto claro.";

/// Lo que se le dice cuando el árbol ya está como el usuario quiere.
pub const GO_ON: &str = "El árbol está bien. Crea el patrón con el árbol tal como está ahora, \
     comprueba que pliega plano y dime cómo ha quedado. No lo pases a 3D: quiero revisarlo antes.";

/// Lo que se le dice cuando el patrón 2D ya está como el usuario quiere.
pub const FOLD_IT: &str = "El patrón está bien. Pliégalo en 3D tal como está ahora y dime cómo ha \
     quedado.";

pub const ALL: [Slash; 11] = [
    slash(
        "diseñar",
        "figura",
        "Diseña una figura, empezando por su árbol",
        Act::Say(
            "Diseña esta figura: {}. Dibuja primero su árbol, dime qué partes has elegido y lo que \
             mide cada una, y espera a que lo revise antes de crear el patrón.",
        ),
    ),
    slash(
        "comprobar",
        "",
        "Busca qué impide plegar el patrón",
        Act::Say(
            "Comprueba si el patrón abierto se puede plegar y explícame qué falla y dónde. No \
             cambies nada todavía.",
        ),
    ),
    slash("esqueleto", "", "Dibuja el esqueleto de la imagen adjunta", Act::Say(SKELETON)),
    slash(
        "corregir",
        "",
        "Arregla lo que impide plegarlo",
        Act::Say(
            "Corrige lo que impide plegar el patrón abierto con los menos cambios posibles, vuelve \
             a comprobarlo y dime qué has cambiado.",
        ),
    ),
    slash(
        "asignar",
        "",
        "Calcula montes y valles",
        Act::Say("Calcula los montes y los valles del patrón abierto y comprueba el resultado."),
    ),
    slash(
        "explicar",
        "",
        "Explica el patrón y cómo plegarlo",
        Act::Say(
            "Explícame el patrón abierto: qué figura o base es, qué parte del papel forma cada \
             cosa y por dónde empezar a plegarlo.",
        ),
    ),
    slash("modelo", "nombre", "Cambia de modelo", Act::Model),
    slash("adjuntar", "", "Añade imágenes o patrones", Act::Attach),
    slash("reintentar", "", "Repite lo último que falló", Act::Retry),
    slash("nueva", "", "Empieza otra conversación", Act::New),
    slash("ajustes", "", "Proveedores, claves y modelos", Act::Settings),
];

/// En minúsculas y sin acentos: se escribe «disenar» o «diseñar».
pub fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// ¿Están las letras de `short` en `long`, en ese orden?
pub fn fuzzy(short: &str, long: &str) -> bool {
    let mut letters = long.chars();
    short.chars().all(|c| letters.any(|l| l == c))
}

/// El comando que se está escribiendo, mientras no haya nada detrás.
pub fn typing(draft: &str) -> Option<&str> {
    draft.strip_prefix('/').filter(|name| !name.contains(char::is_whitespace))
}

/// Los que casan, primero los que empiezan igual.
pub fn matching(name: &str) -> Vec<&'static Slash> {
    let name = plain(name);
    let mut found: Vec<_> = ALL.iter().filter(|s| fuzzy(&name, &plain(s.name))).collect();
    found.sort_by_key(|s| !plain(s.name).starts_with(&name));
    found
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parsed<'a> {
    /// Un mensaje normal.
    Text,
    Run(&'static Slash, &'a str),
    Unknown(&'a str),
}

/// Qué es lo que se va a enviar. Un comando solo se ejecuta con su nombre entero.
pub fn parse(draft: &str) -> Parsed<'_> {
    let Some(rest) = draft.trim().strip_prefix('/') else { return Parsed::Text };
    let (name, arg) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    // «/2 de la hoja» o «/home/…» no pretenden ser un comando.
    if name.is_empty() || !name.chars().all(char::is_alphabetic) {
        return Parsed::Text;
    }
    match ALL.iter().find(|s| plain(s.name) == plain(name)) {
        Some(slash) => Parsed::Run(slash, arg.trim()),
        None => Parsed::Unknown(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA que se encuentran sin acentos y a medias, y que un nombre mal escrito no se
    /// manda al modelo como si fuera un mensaje.
    #[test]
    fn los_comandos_se_encuentran_y_se_leen() {
        let names = |t| matching(t).iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names("").len(), ALL.len());
        assert_eq!(names("disen"), ["diseñar"]);
        assert_eq!(names("a")[..2], ["asignar", "adjuntar"], "primero los que empiezan por a");
        assert_eq!(names("mdl"), ["modelo"]);
        assert_eq!((typing("/mod"), typing("/modelo x"), typing("a/b")), (Some("mod"), None, None));

        let Parsed::Run(slash, arg) = parse("/disenar un zorro ") else { panic!() };
        assert_eq!((slash.name, arg), ("diseñar", "un zorro"));
        assert_eq!(parse("/foo bar"), Parsed::Unknown("foo"));
        for text in ["hola", "/", "/2 de la hoja", "/home/a"] {
            assert_eq!(parse(text), Parsed::Text);
        }
    }

    /// GARANTIZA que lo que pide algo detrás dice qué.
    #[test]
    fn los_encargos_dicen_lo_que_necesitan() {
        for s in &ALL {
            if let Act::Say(text) = s.act {
                assert_eq!(text.contains("{}"), !s.arg.is_empty(), "{}", s.name);
            }
        }
    }
}
