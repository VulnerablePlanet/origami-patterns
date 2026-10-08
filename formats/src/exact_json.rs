//! Lector JSON EXACTO para documentos de proyecto (`load_project`).
//!
//! ## Por qué existe
//!
//! `serde_json` sin la feature `float_roundtrip` lee los `f64` con un camino
//! rápido que NO siempre redondea bien: medido con la sonda C.11, el 99 % de
//! los documentos de 10 pliegues aleatorios y el 100 % de los de 100 no
//! volvían iguales tras `save → load` (≈ 9,4 % de los `f64` aleatorios cambian
//! en el último bit). Activar `float_roundtrip` en `serde_json` NO es una
//! opción: Cargo unifica las features de todo el workspace y movería las
//! huellas doradas del FOLD.
//!
//! Este módulo parsea el texto a un `serde_json::Value` leyendo cada número
//! con `str::parse::<f64>` (correctamente redondeado en la biblioteca
//! estándar); luego `from_value` hace el resto. Solo lo usa `load_project`.
//!
//! ## Robustez
//!
//! Entrada NO confiable (Importar): gramática RFC 8259 estricta (sin ceros a la
//! izquierda, `+`, comas finales, comentarios ni basura tras la raíz), control
//! sin escapar ⇒ error, profundidad máxima 128 (como `serde_json`) y claves
//! duplicadas ⇒ error (como un `struct` derivado). Los errores llevan
//! línea y columna.

use serde_json::{Map, Number, Value};

/// Profundidad máxima de anidamiento (paridad con `serde_json`).
const MAX_DEPTH: usize = 128;

/// Error de lectura, con la posición (1-based) donde se detectó.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExactJsonError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

impl std::fmt::Display for ExactJsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} en la línea {}, columna {}", self.message, self.line, self.column)
    }
}

impl std::error::Error for ExactJsonError {}

/// Parsea `text` (un único valor JSON) a un `Value` con los números exactos.
pub fn parse(text: &str) -> Result<Value, ExactJsonError> {
    let mut p = Parser { text, bytes: text.as_bytes(), pos: 0 };
    p.skip_ws();
    let value = p.value(0)?;
    p.skip_ws();
    if p.pos < p.bytes.len() {
        return Err(p.error_at(p.pos, "caracteres sobrantes tras el valor"));
    }
    Ok(value)
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl Parser<'_> {
    fn error_at(&self, at: usize, message: &str) -> ExactJsonError {
        let mut at = at.min(self.bytes.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        let before = &self.text[..at];
        let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let column = before[line_start..].chars().count() + 1;
        ExactJsonError { message: message.to_string(), line, column }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, byte: u8, what: &str) -> Result<(), ExactJsonError> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.error_at(self.pos, what))
        }
    }

    fn literal(&mut self, word: &str, value: Value) -> Result<Value, ExactJsonError> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(self.error_at(self.pos, "valor no válido"))
        }
    }

    /// `depth` = niveles de array/objeto ya abiertos.
    fn value(&mut self, depth: usize) -> Result<Value, ExactJsonError> {
        match self.peek() {
            None => Err(self.error_at(self.pos, "fin de entrada inesperado")),
            Some(b'n') => self.literal("null", Value::Null),
            Some(b't') => self.literal("true", Value::Bool(true)),
            Some(b'f') => self.literal("false", Value::Bool(false)),
            Some(b'"') => self.string().map(Value::String),
            Some(b'[') => self.array(depth),
            Some(b'{') => self.object(depth),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.error_at(self.pos, "valor no válido")),
        }
    }

    fn enter(&self, depth: usize) -> Result<usize, ExactJsonError> {
        if depth >= MAX_DEPTH {
            return Err(self.error_at(self.pos, "profundidad máxima de anidamiento superada"));
        }
        Ok(depth + 1)
    }

    fn array(&mut self, depth: usize) -> Result<Value, ExactJsonError> {
        let depth = self.enter(depth)?;
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            self.skip_ws();
            items.push(self.value(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(self.error_at(self.pos, "se esperaba `,` o `]`")),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, ExactJsonError> {
        let depth = self.enter(depth)?;
        self.pos += 1; // '{'
        let mut map = Map::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.error_at(self.pos, "se esperaba una clave entre comillas"));
            }
            let key_pos = self.pos;
            let key = self.string()?;
            self.skip_ws();
            self.expect(b':', "se esperaba `:` tras la clave")?;
            self.skip_ws();
            let value = self.value(depth)?;
            if map.insert(key.clone(), value).is_some() {
                return Err(self.error_at(key_pos, &format!("clave duplicada `{key}`")));
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(map));
                }
                _ => return Err(self.error_at(self.pos, "se esperaba `,` o `}`")),
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, ExactJsonError> {
        let mut v = 0u32;
        for _ in 0..4 {
            let d = match self.peek() {
                Some(b @ b'0'..=b'9') => b - b'0',
                Some(b @ b'a'..=b'f') => b - b'a' + 10,
                Some(b @ b'A'..=b'F') => b - b'A' + 10,
                _ => return Err(self.error_at(self.pos, "escape \\u incompleto")),
            };
            v = v * 16 + u32::from(d);
            self.pos += 1;
        }
        Ok(v)
    }

    fn string(&mut self) -> Result<String, ExactJsonError> {
        self.pos += 1; // '"'
        let mut out = String::new();
        loop {
            // Tramo sin escapes: se copia de golpe (el texto ya es UTF-8 válido).
            let start = self.pos;
            while let Some(b) = self.peek() {
                if b == b'"' || b == b'\\' || b < 0x20 {
                    break;
                }
                self.pos += 1;
            }
            out.push_str(&self.text[start..self.pos]);
            match self.peek() {
                None => return Err(self.error_at(self.pos, "cadena sin cerrar")),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    let esc = self.peek();
                    self.pos += 1;
                    match esc {
                        Some(b'"') => out.push('"'),
                        Some(b'\\') => out.push('\\'),
                        Some(b'/') => out.push('/'),
                        Some(b'b') => out.push('\u{8}'),
                        Some(b'f') => out.push('\u{c}'),
                        Some(b'n') => out.push('\n'),
                        Some(b'r') => out.push('\r'),
                        Some(b't') => out.push('\t'),
                        Some(b'u') => out.push(self.unicode_escape()?),
                        _ => return Err(self.error_at(self.pos - 1, "escape no válido")),
                    }
                }
                Some(_) => {
                    return Err(self.error_at(self.pos, "carácter de control sin escapar"));
                }
            }
        }
    }

    /// Tras `\u`: un escape BMP o un par sustituto completo.
    fn unicode_escape(&mut self) -> Result<char, ExactJsonError> {
        let at = self.pos - 2;
        let first = self.hex4()?;
        let code = match first {
            0xD800..=0xDBFF => {
                if !self.bytes[self.pos..].starts_with(b"\\u") {
                    return Err(self.error_at(at, "sustituto alto sin su pareja"));
                }
                self.pos += 2;
                let second = self.hex4()?;
                if !(0xDC00..=0xDFFF).contains(&second) {
                    return Err(self.error_at(at, "sustituto alto sin su pareja"));
                }
                0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
            }
            0xDC00..=0xDFFF => return Err(self.error_at(at, "sustituto bajo sin su pareja")),
            other => other,
        };
        char::from_u32(code).ok_or_else(|| self.error_at(at, "escape \\u no válido"))
    }

    fn digits(&mut self) -> usize {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        self.pos - start
    }

    /// Gramática RFC 8259 y lectura EXACTA: entero ⇒ `u64`/`i64`; resto (o
    /// desborde, o `-0`) ⇒ `str::parse::<f64>`.
    fn number(&mut self) -> Result<Value, ExactJsonError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(self.error_at(self.pos, "cero a la izquierda"));
                }
            }
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return Err(self.error_at(self.pos, "número sin dígitos")),
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            if self.digits() == 0 {
                return Err(self.error_at(self.pos, "faltan dígitos tras el punto decimal"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if self.digits() == 0 {
                return Err(self.error_at(self.pos, "faltan dígitos en el exponente"));
            }
        }
        let literal = &self.text[start..self.pos];
        if !is_float && literal != "-0" {
            let entero = if literal.starts_with('-') {
                literal.parse::<i64>().ok().map(Number::from)
            } else {
                literal.parse::<u64>().ok().map(Number::from)
            };
            if let Some(n) = entero {
                return Ok(Value::Number(n));
            }
        }
        let f: f64 = literal.parse().map_err(|_| self.error_at(start, "número no válido"))?;
        Number::from_f64(f)
            .map(Value::Number)
            .ok_or_else(|| self.error_at(start, "número fuera de rango"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> Value {
        parse(s).unwrap_or_else(|e| panic!("`{s}` debía aceptarse: {e}"))
    }

    fn bad(s: &str) -> ExactJsonError {
        match parse(s) {
            Ok(v) => panic!("`{s}` debía rechazarse, dio {v}"),
            Err(e) => e,
        }
    }

    #[test]
    fn acepta_la_gramatica_valida() {
        let validas = [
            "null",
            "true",
            "false",
            "0",
            "-0",
            "12",
            "-12",
            "1.5",
            "-1.5e3",
            "1E+3",
            "1e-3",
            "0.0",
            "\"\"",
            "\"abc\"",
            "\"a\\nb\\t\\\\\\/\\\"\"",
            "\"\\u00e9\"",
            "\"\\ud83d\\ude00\"",
            "\"ñ😀\"",
            "[]",
            "{}",
            "[1,2,3]",
            " \t\r\n[ 1 , { \"a\" : null } ] \n",
            "{\"a\":{\"b\":[true,false,null]}}",
        ];
        for s in validas {
            ok(s);
        }
    }

    #[test]
    fn rechaza_lo_que_rfc_8259_no_admite() {
        let invalidas = [
            "",
            " ",
            "01",
            "-01",
            "+1",
            "1.",
            ".5",
            "-",
            "1e",
            "1e+",
            "0x10",
            "NaN",
            "Infinity",
            "-Infinity",
            "1e400",
            "-1e400",
            "[1,]",
            "[,1]",
            "[1 2]",
            "{\"a\":1,}",
            "{a:1}",
            "{'a':1}",
            "{\"a\" 1}",
            "{\"a\":}",
            "[1] x",
            "[1][2]",
            "// c\n1",
            "/* c */ 1",
            "[1, /* c */ 2]",
            "\"abc",
            "\"a\nb\"",
            "\"a\tb\"",
            "\"\\x41\"",
            "\"\\u12\"",
            "\"\\u12G4\"",
            "\"\\ud800\"",
            "\"\\udc00\"",
            "\"\\ud800\\u0041\"",
            "\"\\ud800x\"",
            "nul",
            "truee",
            "True",
            "\u{feff}1",
            "{\"a\":1,\"a\":2}",
            "{\"a\":{\"b\":1,\"b\":1}}",
        ];
        for s in invalidas {
            bad(s);
        }
    }

    #[test]
    fn los_errores_llevan_linea_y_columna() {
        assert!(bad("[01]").message.contains("cero a la izquierda"));
        let e = bad("{\n  \"a\": 1,\n  \"b\": ?\n}");
        assert_eq!((e.line, e.column), (3, 8), "{e}");
        assert!(e.to_string().contains("línea 3, columna 8"), "{e}");
        let e = bad("[1,2");
        assert_eq!((e.line, e.column), (1, 5), "{e}");
    }

    #[test]
    fn la_profundidad_128_pasa_y_la_129_es_error_sin_desbordar_la_pila() {
        let anidar = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        ok(&anidar(128));
        let e = bad(&anidar(129));
        assert!(e.message.contains("profundidad"), "{e}");
        // Mucho más profundo: tiene que cortar al llegar al tope, no recorrer todo.
        let e = bad(&"[".repeat(1_000_000));
        assert!(e.message.contains("profundidad"), "{e}");
        let objetos = format!("{}1{}", "{\"a\":".repeat(129), "}".repeat(129));
        assert!(bad(&objetos).message.contains("profundidad"));
    }

    #[test]
    fn las_claves_duplicadas_son_error() {
        let e = bad("{\"x\":1,\"x\":2}");
        assert!(e.message.contains("duplicada"), "{e}");
    }

    /// Lee `texto` como número y devuelve los bits del `f64` resultante.
    fn bits(texto: &str) -> u64 {
        ok(texto).as_f64().unwrap_or_else(|| panic!("`{texto}` no es f64")).to_bits()
    }

    /// Generador congruencial lineal (Knuth MMIX), semilla fija: determinista.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            // Los bits bajos de un LCG son malos: se mezcla con los altos.
            self.0 ^ (self.0 >> 29)
        }
    }

    /// GARANTIZA la exactitud: ≥ 10.000 `f64` (mitad con exponentes de todo el
    /// rango, mitad en [0, 4) como las coordenadas de un papel) escritos con las
    /// TRES representaciones habituales —la más corta (`ryu`, la que escribe
    /// `save_project`), la de `{:?}` y la exponencial `{:e}`— vuelven con los
    /// MISMOS bits. Es lo que el lector por defecto de `serde_json` no cumple.
    #[test]
    fn diez_mil_f64_aleatorios_vuelven_bit_a_bit() {
        let mut rng = Lcg(0x5EED_0001);
        let mut comprobados = 0;
        while comprobados < 10_000 {
            let x = if comprobados % 2 == 0 {
                f64::from_bits(rng.next())
            } else {
                (rng.next() >> 11) as f64 / (1u64 << 53) as f64 * 4.0
            };
            if !x.is_finite() {
                continue;
            }
            for texto in [serde_json::to_string(&x).unwrap(), format!("{x:?}"), format!("{x:e}")] {
                assert_eq!(bits(&texto), x.to_bits(), "`{texto}` ({:#x})", x.to_bits());
            }
            comprobados += 1;
        }
    }

    /// Lista adversarial: los casos donde un camino rápido falla o se desvía.
    #[test]
    fn los_casos_adversariales_vuelven_bit_a_bit() {
        let casos: &[f64] = &[
            0.0,
            -0.0,
            0.1,
            0.2,
            0.3,
            1.0 / 3.0,
            f64::MIN_POSITIVE,
            f64::MIN_POSITIVE / 2.0,
            5e-324, // el subnormal más pequeño
            1e-320,
            f64::from_bits(0x000F_FFFF_FFFF_FFFF), // máximo subnormal
            2.2250738585072014e-308,               // MIN_POSITIVE
            f64::MAX,
            f64::MIN,
            f64::EPSILON,
            9007199254740993.0, // 2^53 + 1 no es representable: se redondea
            9007199254740992.0,
            9007199254740991.0,
            1.7976931348623157e308,
            4.35,
            0.7,
            1e23, // la mitad exacta entre dos dobles
            8.41e21,
            1e22,
            5e-5,
            123456789012345678901234567890.0,
        ];
        for &x in casos {
            for texto in [serde_json::to_string(&x).unwrap(), format!("{x:?}"), format!("{x:e}")] {
                assert_eq!(bits(&texto), x.to_bits(), "`{texto}`");
            }
        }
        // Vecinos de empates: el decimal que cae EXACTAMENTE a medio camino entre
        // dos dobles se redondea al par; uno más y uno menos, a su lado.
        assert_eq!(bits("9007199254740993"), 9007199254740992.0f64.to_bits(), "2^53+1 → par");
        assert_eq!(bits("9007199254740993.0"), 9007199254740992.0f64.to_bits());
        assert_eq!(bits("9007199254740995"), 9007199254740996.0f64.to_bits(), "2^53+3 → par");
        assert_eq!(bits("9007199254740993.0000000001"), 9007199254740994.0f64.to_bits());
        assert_eq!(bits("9007199254740992.9999999999"), 9007199254740992.0f64.to_bits());
        // Desborda u64 → f64; el límite del i64 se queda entero.
        assert_eq!(bits("18446744073709551616"), 18446744073709551616.0f64.to_bits());
        assert_eq!(ok("18446744073709551615").as_u64(), Some(u64::MAX));
        assert_eq!(ok("-9223372036854775808").as_i64(), Some(i64::MIN));
        assert!(ok("-9223372036854775809").is_f64());
    }

    #[test]
    fn enteros_y_flotantes_se_distinguen_como_serde_json() {
        assert_eq!(ok("7").as_u64(), Some(7));
        assert_eq!(ok("-7").as_i64(), Some(-7));
        assert!(ok("7.0").is_f64());
        assert!(ok("7e0").is_f64());
        // `-0` es un cero NEGATIVO: no cabe en un entero sin perder el signo.
        let cero = ok("-0").as_f64().unwrap();
        assert_eq!(cero.to_bits(), (-0.0f64).to_bits());
    }

    #[test]
    fn el_contenido_de_las_cadenas_es_el_correcto() {
        assert_eq!(ok("\"a\\u00e9\\ud83d\\ude00\\n\""), Value::String("aé😀\n".into()));
        assert_eq!(ok("{\"k\":[1,\"x\"]}")["k"][1], "x");
    }

    /// PARIDAD de aceptación/rechazo con `serde_json::from_str::<Value>` sobre un
    /// corpus: documentos reales del workspace (lo que generan los tests) más
    /// TODAS las truncaciones y TODAS las supresiones de un carácter de ellos.
    /// Las supresiones que crean una clave duplicada se saltan (serde_json las
    /// acepta en un `Value`; aquí son error a propósito).
    #[test]
    fn paridad_de_aceptacion_con_serde_json() {
        use crate::project::save_project;
        use editor_core::document::EditorDocument;
        use engine::planar::SegmentAssignment;

        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.add_crease((0.5, 0.0), (0.5, 2.0), SegmentAssignment::Mountain).unwrap();
        d.add_crease((0.0, 0.25), (2.0, 0.25), SegmentAssignment::Valley).unwrap();
        d.add_reference((0.0, 0.0), (2.0, 2.0)).unwrap();
        let mut corpus = vec![
            save_project("é\"\\ñ", &d, None),
            save_project("x", &EditorDocument::new(1.0, 4).unwrap(), None),
            "[1, -2, 3.5e-3, 1E+2, \"\\u00e9\", null, true, {\"a\": []}]".to_string(),
        ];
        corpus.push(corpus[2].replace(' ', ""));

        let mut comparadas = 0usize;
        for doc in &corpus {
            let mut variantes = vec![doc.clone()];
            for (i, _) in doc.char_indices() {
                variantes.push(doc[..i].to_string());
                let mut s = doc.clone();
                s.remove(i);
                variantes.push(s);
            }
            for v in variantes {
                let mio = parse(&v);
                if matches!(&mio, Err(e) if e.message.contains("duplicada")) {
                    continue;
                }
                let std = serde_json::from_str::<Value>(&v);
                assert_eq!(
                    mio.is_ok(),
                    std.is_ok(),
                    "discrepancia de aceptación en `{v}`: exacto={mio:?} serde={std:?}"
                );
                if let (Ok(a), Ok(b)) = (&mio, &std) {
                    // Mismo árbol salvo bits de los f64 (eso es justo lo que difiere).
                    assert_eq!(forma(a), forma(b), "forma distinta en `{v}`");
                }
                comparadas += 1;
            }
        }
        assert!(comparadas > 1000, "el corpus es demasiado pequeño: {comparadas}");
    }

    /// Estructura sin los valores numéricos exactos.
    fn forma(v: &Value) -> String {
        match v {
            Value::Number(n) => {
                if n.is_f64() {
                    "f".into()
                } else {
                    "i".into()
                }
            }
            Value::Array(a) => format!("[{}]", a.iter().map(forma).collect::<Vec<_>>().join(",")),
            Value::Object(m) => format!(
                "{{{}}}",
                m.iter().map(|(k, v)| format!("{k:?}:{}", forma(v))).collect::<Vec<_>>().join(",")
            ),
            otro => otro.to_string(),
        }
    }
}
