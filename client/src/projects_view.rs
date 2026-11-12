//! Lógica PURA de la lista de proyectos: en qué orden se enseñan y cómo se dice
//! «cuándo» se tocaron por última vez. Sin Bevy ni egui: se prueba con datos.
//!
//! Es el cimiento de la pantalla de proyectos (F4 le añadirá búsqueda y otros
//! órdenes): por eso el criterio de empate está fijado desde ya. Sin él, dos
//! proyectos guardados en el mismo milisegundo cambiarían de sitio de un
//! refresco al siguiente y la lista «bailaría».

use project_store::{trash_days_left, ListedProject, ProjectId, UtcMillis};

/// Los proyectos ACTIVOS en el orden de la lista: el modificado más
/// recientemente primero y, a igual fecha, por `ProjectId` (un orden total y
/// estable que no depende del orden en que el almacén los devolvió).
pub fn ordered_projects(projects: &[ListedProject]) -> Vec<&ListedProject> {
    sorted_projects(projects, SortOrder::Modified)
}

/// Una fila de la vista «Papelera».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashRow {
    pub id: ProjectId,
    pub name: String,
    pub days_left: u32,
    /// «Se elimina hoy» / «Se elimina en 1 día» / «Se elimina en N días».
    pub label: String,
}

/// «Se elimina en N días»; con 0 días, «Se elimina hoy».
pub fn days_label(days: u32) -> String {
    match days {
        0 => "Se elimina hoy".to_string(),
        1 => "Se elimina en 1 día".to_string(),
        n => format!("Se elimina en {n} días"),
    }
}

/// Los proyectos de la papelera, el eliminado más recientemente primero (empate
/// por id), con los días que les quedan.
pub fn trash_rows(projects: &[ListedProject], now: UtcMillis) -> Vec<TrashRow> {
    let mut trashed: Vec<(UtcMillis, &ListedProject)> =
        projects.iter().filter_map(|p| p.meta.trashed_at.map(|at| (at, p))).collect();
    trashed.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.meta.id.cmp(&b.1.meta.id)));
    trashed
        .into_iter()
        .map(|(at, p)| {
            let days_left = trash_days_left(at, now);
            TrashRow {
                id: p.meta.id,
                name: p.meta.name.as_str().to_string(),
                days_left,
                label: days_label(days_left),
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Búsqueda (T16.1): sin mayúsculas ni diacríticos, sin dependencias
// ---------------------------------------------------------------------------

/// Minúsculas y sin diacríticos: «Ñandú» → «nandu», «Vacío» → «vacio». Cubre
/// Latin-1 y Latin Extendido-A (U+00C0–U+017F) más los acentos combinados
/// (U+0300–U+036F); lo demás pasa por `to_lowercase` tal cual. Propio a propósito:
/// `unicode-normalization` no entra por una tabla que cabe en una pantalla.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        fold_char(c, &mut out);
    }
    out
}

/// Pliega UNA letra ya en minúscula.
fn fold_char(c: char, out: &mut String) {
    let folded: &str = match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĳ' => "ij",
        'ĵ' => "j",
        'ķ' | 'ĸ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' | 'ŉ' | 'ŋ' => "n",
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ſ' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' => "t",
        'þ' => "th",
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        // Acentos combinados (texto en NFD): se descartan.
        '\u{0300}'..='\u{036f}' => "",
        other => {
            out.push(other);
            return;
        }
    };
    out.push_str(folded);
}

/// ¿El nombre contiene lo buscado? Vacío (o solo espacios) lo acepta todo.
pub fn matches_query(name: &str, query: &str) -> bool {
    let query = fold(query.trim());
    query.is_empty() || fold(name).contains(&query)
}

/// Lo que se dice cuando la búsqueda no encuentra nada.
pub fn no_results_message(query: &str) -> String {
    format!("Ningún proyecto coincide con «{}».", query.trim())
}

// ---------------------------------------------------------------------------
// Orden (T16.2)
// ---------------------------------------------------------------------------

/// Cómo se ordena la lista de proyectos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    /// Lo modificado más recientemente primero (el de siempre).
    #[default]
    Modified,
    /// Por nombre, «natural»: «Sin título 2» antes que «Sin título 10».
    Name,
    /// Lo creado más recientemente primero.
    Created,
}

impl SortOrder {
    pub const ALL: [SortOrder; 3] = [SortOrder::Modified, SortOrder::Name, SortOrder::Created];

    pub fn label(self) -> &'static str {
        match self {
            SortOrder::Modified => "Más recientes",
            SortOrder::Name => "Nombre",
            SortOrder::Created => "Fecha de creación",
        }
    }

    /// Cómo viaja en `prefs.json`.
    pub fn as_pref(self) -> &'static str {
        match self {
            SortOrder::Modified => "modified",
            SortOrder::Name => "name",
            SortOrder::Created => "created",
        }
    }

    /// Lo contrario; algo desconocido o ausente es el orden por defecto (una
    /// preferencia ilegible nunca es un error).
    pub fn from_pref(pref: Option<&str>) -> SortOrder {
        SortOrder::ALL.into_iter().find(|o| Some(o.as_pref()) == pref).unwrap_or_default()
    }
}

/// Comparación NATURAL de dos textos ya plegados: los grupos de dígitos se comparan
/// por su valor («2» < «10»), sin desbordar con números larguísimos (se comparan
/// como texto, por longitud y luego por dígitos). Si todo empata en valor («a02» y
/// «a2»), decide el texto crudo: el orden es total y no depende de quién llegó antes.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut left, mut right) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let run = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(c) = it.next_if(char::is_ascii_digit) {
                        digits.push(c);
                    }
                    digits.trim_start_matches('0').to_string()
                };
                let (ra, rb) = (run(&mut left), run(&mut right));
                match ra.len().cmp(&rb.len()).then_with(|| ra.cmp(&rb)) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            (Some(x), Some(y)) => {
                match x.cmp(&y) {
                    Ordering::Equal => {}
                    other => return other,
                }
                left.next();
                right.next();
            }
        }
    }
}

/// Los proyectos ACTIVOS en el orden pedido. Todos los órdenes son totales: el
/// empate final es el `ProjectId`.
pub fn sorted_projects(projects: &[ListedProject], order: SortOrder) -> Vec<&ListedProject> {
    let mut visible: Vec<(String, &ListedProject)> = projects
        .iter()
        .filter(|p| p.meta.trashed_at.is_none())
        .map(|p| (fold(p.meta.name.as_str()), p))
        .collect();
    visible.sort_by(|(fa, a), (fb, b)| {
        let primary = match order {
            SortOrder::Modified => b.meta.modified_at.cmp(&a.meta.modified_at),
            SortOrder::Created => b.meta.created_at.cmp(&a.meta.created_at),
            SortOrder::Name => natural_cmp(fa, fb),
        };
        primary.then_with(|| a.meta.id.cmp(&b.meta.id))
    });
    visible.into_iter().map(|(_, p)| p).collect()
}

// ---------------------------------------------------------------------------
// Miniaturas perezosas (T16.3): qué tarjetas piden su miniatura
// ---------------------------------------------------------------------------

/// Los índices de tarjeta (en la lista ya filtrada y ordenada) que caen dentro del
/// recorte visible de un rejilla de `cols` columnas con filas de `row_height`, MÁS
/// `margin` píxeles por arriba y por abajo (una pantalla de margen para que al
/// desplazarse la miniatura ya esté lista). `scroll_top` es lo desplazado y
/// `view_height` el alto visible. Lógica pura: se prueba con 200 proyectos sin egui.
pub fn visible_range(
    total: usize,
    cols: usize,
    row_height: f32,
    scroll_top: f32,
    view_height: f32,
    margin: f32,
) -> std::ops::Range<usize> {
    let cols = cols.max(1);
    if row_height <= 0.0 {
        return 0..total;
    }
    let top = (scroll_top - margin).max(0.0);
    let bottom = (scroll_top + view_height + margin).max(0.0);
    // Las filas que cruzan [top, bottom): la primera por abajo, la última por arriba.
    let first_row = (top / row_height).floor() as usize;
    let end_row = (bottom / row_height).ceil() as usize;
    let start = first_row.saturating_mul(cols).min(total);
    let end = end_row.saturating_mul(cols).min(total);
    start..end.max(start)
}

const SECOND_MS: i64 = 1_000;
const MINUTE_MS: i64 = 60 * SECOND_MS;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;
const MONTH_DAYS: i64 = 30;
const YEAR_DAYS: i64 = 365;

/// «hace 3 min», «ayer», «hace 2 meses»… Un reloj atrasado (la fecha cae en el
/// futuro) no inventa un «dentro de»: se lee como «hace unos segundos».
pub fn relative_time(now: UtcMillis, then: UtcMillis) -> String {
    let elapsed = now.0.saturating_sub(then.0);
    if elapsed < MINUTE_MS {
        return "hace unos segundos".to_string();
    }
    if elapsed < HOUR_MS {
        return format!("hace {} min", elapsed / MINUTE_MS);
    }
    if elapsed < DAY_MS {
        return format!("hace {} h", elapsed / HOUR_MS);
    }
    let days = elapsed / DAY_MS;
    if days == 1 {
        return "ayer".to_string();
    }
    if days < MONTH_DAYS {
        return format!("hace {days} días");
    }
    if days < YEAR_DAYS {
        let months = days / MONTH_DAYS;
        return if months == 1 { "hace 1 mes".to_string() } else { format!("hace {months} meses") };
    }
    let years = days / YEAR_DAYS;
    if years == 1 {
        "hace 1 año".to_string()
    } else {
        format!("hace {years} años")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_store::{
        Health, IdSource, ProjectId, ProjectMeta, ProjectName, RandomIdsForTests, UtcMillis,
    };

    fn listed(id: ProjectId, name: &str, modified: i64, trashed: Option<i64>) -> ListedProject {
        ListedProject {
            meta: ProjectMeta {
                id,
                name: ProjectName::parse(name).unwrap(),
                created_at: UtcMillis(0),
                modified_at: UtcMillis(modified),
                trashed_at: trashed.map(UtcMillis),
                format_version: 1,
                revision: 0,
            },
            health: Health::Ok,
            locked_elsewhere: false,
            cache_stale: false,
        }
    }

    fn ids(n: usize) -> Vec<ProjectId> {
        let src = RandomIdsForTests::new(11);
        let mut v: Vec<ProjectId> = (0..n).map(|_| src.new_id()).collect();
        v.sort();
        v
    }

    fn names(v: &[&ListedProject]) -> Vec<String> {
        v.iter().map(|p| p.meta.name.as_str().to_string()).collect()
    }

    #[test]
    fn el_modificado_mas_recientemente_va_primero() {
        let id = ids(3);
        let lista = [
            listed(id[0], "viejo", 100, None),
            listed(id[1], "nuevo", 300, None),
            listed(id[2], "medio", 200, None),
        ];
        assert_eq!(names(&ordered_projects(&lista)), ["nuevo", "medio", "viejo"]);
    }

    #[test]
    fn los_empates_se_deshacen_por_id_y_no_dependen_del_orden_de_entrada() {
        let id = ids(3); // ya ordenados: id[0] < id[1] < id[2]
        let a = listed(id[0], "a", 500, None);
        let b = listed(id[1], "b", 500, None);
        let c = listed(id[2], "c", 500, None);
        let uno = [c.clone(), a.clone(), b.clone()];
        let otro = [b, c, a];
        assert_eq!(names(&ordered_projects(&uno)), ["a", "b", "c"]);
        assert_eq!(names(&ordered_projects(&otro)), ["a", "b", "c"]);
    }

    #[test]
    fn la_papelera_no_sale_en_la_lista_de_activos() {
        let id = ids(2);
        let lista = [listed(id[0], "vivo", 1, None), listed(id[1], "borrado", 9, Some(5))];
        assert_eq!(names(&ordered_projects(&lista)), ["vivo"]);
    }

    #[test]
    fn una_lista_vacia_da_una_lista_vacia() {
        assert!(ordered_projects(&[]).is_empty());
    }

    fn hace(ms: i64) -> String {
        relative_time(UtcMillis(10_000_000_000_000), UtcMillis(10_000_000_000_000 - ms))
    }

    #[test]
    fn fechas_relativas_en_cada_tramo() {
        assert_eq!(hace(0), "hace unos segundos");
        assert_eq!(hace(59_999), "hace unos segundos");
        assert_eq!(hace(60_000), "hace 1 min");
        assert_eq!(hace(3 * 60_000 + 59_000), "hace 3 min");
        assert_eq!(hace(59 * 60_000 + 59_999), "hace 59 min");
        assert_eq!(hace(60 * 60_000), "hace 1 h");
        assert_eq!(hace(23 * 3_600_000 + 3_599_999), "hace 23 h");
        assert_eq!(hace(24 * 3_600_000), "ayer");
        assert_eq!(hace(47 * 3_600_000), "ayer");
        assert_eq!(hace(2 * 86_400_000), "hace 2 días");
        assert_eq!(hace(29 * 86_400_000), "hace 29 días");
        assert_eq!(hace(30 * 86_400_000), "hace 1 mes");
        assert_eq!(hace(75 * 86_400_000), "hace 2 meses");
        assert_eq!(hace(364 * 86_400_000), "hace 12 meses");
        assert_eq!(hace(365 * 86_400_000), "hace 1 año");
        assert_eq!(hace(800 * 86_400_000), "hace 2 años");
    }

    #[test]
    fn un_reloj_atrasado_no_inventa_un_dentro_de() {
        let ahora = UtcMillis(1_000);
        assert_eq!(relative_time(ahora, UtcMillis(5_000_000)), "hace unos segundos");
    }

    // ---- Papelera (T15.3) ----

    #[test]
    fn los_dias_restantes_se_dicen_en_espanol_y_con_cero_es_hoy() {
        assert_eq!(days_label(0), "Se elimina hoy");
        assert_eq!(days_label(1), "Se elimina en 1 día");
        assert_eq!(days_label(2), "Se elimina en 2 días");
        assert_eq!(days_label(30), "Se elimina en 30 días");
    }

    const DAY: i64 = 86_400_000;

    #[test]
    fn la_papelera_ensena_solo_lo_eliminado_con_el_mas_reciente_primero() {
        let id = ids(4);
        let now = 100 * DAY;
        let lista = [
            listed(id[0], "activo", 1, None),
            listed(id[1], "viejo", 1, Some(now - 20 * DAY)),
            listed(id[2], "nuevo", 1, Some(now - DAY)),
            listed(id[3], "medio", 1, Some(now - 10 * DAY)),
        ];
        let rows = trash_rows(&lista, UtcMillis(now));
        let names: Vec<_> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["nuevo", "medio", "viejo"]);
        let days: Vec<_> = rows.iter().map(|r| r.days_left).collect();
        assert_eq!(days, [29, 20, 10]);
        assert_eq!(rows[0].label, "Se elimina en 29 días");
    }

    #[test]
    fn el_ultimo_dia_dice_se_elimina_hoy_y_un_reloj_atrasado_no_pasa_de_30() {
        let id = ids(2);
        let now = 100 * DAY;
        let lista = [
            // Le quedan 12 h: sigue siendo «1 día»; con 0 ms restantes, «hoy».
            listed(id[0], "casi", 1, Some(now - 30 * DAY + DAY / 2)),
            listed(id[1], "hoy", 1, Some(now - 30 * DAY)),
        ];
        let rows = trash_rows(&lista, UtcMillis(now));
        let by_name = |n: &str| rows.iter().find(|r| r.name == n).unwrap().clone();
        assert_eq!(by_name("casi").days_left, 1);
        assert_eq!(by_name("hoy").days_left, 0);
        assert_eq!(by_name("hoy").label, "Se elimina hoy");
        let futuro = [listed(id[0], "futuro", 1, Some(now + 50 * DAY))];
        assert_eq!(trash_rows(&futuro, UtcMillis(now))[0].days_left, 30);
    }

    #[test]
    fn los_empates_de_la_papelera_se_deshacen_por_id() {
        let id = ids(2);
        let lista = [listed(id[1], "b", 1, Some(5 * DAY)), listed(id[0], "a", 1, Some(5 * DAY))];
        let names: Vec<_> =
            trash_rows(&lista, UtcMillis(6 * DAY)).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["a", "b"]);
    }

    // ---- Búsqueda (T16.1) ----

    /// Cada grupo: lo que debe quedar y TODAS las letras (mayúsculas y minúsculas) de
    /// U+00C0–U+017F que pliegan a eso. Es el oráculo independiente de la tabla.
    const GRUPOS: &[(&str, &str)] = &[
        ("a", "àáâãäåāăąÀÁÂÃÄÅĀĂĄ"),
        ("c", "çćĉċčÇĆĈĊČ"),
        ("d", "ďđðĎĐÐ"),
        ("e", "èéêëēĕėęěÈÉÊËĒĔĖĘĚ"),
        ("g", "ĝğġģĜĞĠĢ"),
        ("h", "ĥħĤĦ"),
        ("i", "ìíîïĩīĭįıÌÍÎÏĨĪĬĮİ"),
        ("j", "ĵĴ"),
        ("k", "ķĸĶ"),
        ("l", "ĺļľŀłĹĻĽĿŁ"),
        ("n", "ñńņňŉŋÑŃŅŇŊ"),
        ("o", "òóôõöøōŏőÒÓÔÕÖØŌŎŐ"),
        ("r", "ŕŗřŔŖŘ"),
        ("s", "śŝşšſŚŜŞŠ"),
        ("t", "ţťŧŢŤŦ"),
        ("u", "ùúûüũūŭůűųÙÚÛÜŨŪŬŮŰŲ"),
        ("w", "ŵŴ"),
        ("y", "ýÿŷÝŸŶ"),
        ("z", "źżžŹŻŽ"),
        ("ae", "æÆ"),
        ("oe", "œŒ"),
        ("ij", "ĳĲ"),
        ("ss", "ß"),
        ("th", "þÞ"),
    ];

    #[test]
    fn la_tabla_pliega_cada_letra_de_latin_1_y_extendido_a() {
        for (esperado, letras) in GRUPOS {
            for letra in letras.chars() {
                assert_eq!(
                    fold(&letra.to_string()),
                    *esperado,
                    "U+{:04X} «{letra}» debía plegar a «{esperado}»",
                    letra as u32
                );
            }
        }
    }

    /// Ninguna letra del rango se queda sin plegar: lo que no está en un grupo tiene
    /// que ser `×` o `÷` (que no son letras y pasan tal cual).
    #[test]
    fn el_rango_u00c0_a_u017f_esta_completo() {
        let cubiertas: Vec<char> = GRUPOS.iter().flat_map(|(_, l)| l.chars()).collect();
        for cp in 0x00C0u32..=0x017F {
            let c = char::from_u32(cp).unwrap();
            if c == '×' || c == '÷' {
                assert_eq!(fold(&c.to_string()), c.to_string(), "no es una letra: no se toca");
                continue;
            }
            assert!(cubiertas.contains(&c), "U+{cp:04X} «{c}» falta en la tabla");
        }
    }

    #[test]
    fn el_pliegue_baja_a_minusculas_y_respeta_lo_demas() {
        assert_eq!(fold("Ñandú"), "nandu");
        assert_eq!(fold("VACÍO"), "vacio");
        assert_eq!(fold("Sin título 10"), "sin titulo 10");
        assert_eq!(fold("Grulla 鶴 №3"), "grulla 鶴 №3", "lo que no es latino pasa tal cual");
        assert_eq!(fold(""), "");
    }

    #[test]
    fn los_acentos_combinados_tambien_se_quitan() {
        assert_eq!(fold("e\u{301}"), "e", "e + acento combinado (NFD)");
        assert_eq!(fold("n\u{303}"), "n");
        assert_eq!(fold("İ"), "i", "la I con punto minuscula a i + punto combinado");
        assert_eq!(fold("a\u{300}b\u{36f}"), "ab", "los dos extremos del bloque combinado");
        assert_eq!(fold("a\u{2ff}"), "a\u{2ff}", "y nada fuera de él");
    }

    #[test]
    fn buscar_vac_encuentra_vacio_y_viceversa() {
        assert!(matches_query("Vacío", "vac"));
        assert!(matches_query("Vacio", "vacío"));
        assert!(matches_query("Ñandú", "NANDU"));
        assert!(matches_query("Mi grulla", "grulla"));
        assert!(matches_query("Mi grulla", "i gru"), "contiene, no solo empieza");
        assert!(!matches_query("Rana", "grulla"));
    }

    #[test]
    fn la_busqueda_vacia_lo_acepta_todo_y_los_espacios_alrededor_no_cuentan() {
        assert!(matches_query("Rana", ""));
        assert!(matches_query("Rana", "   "));
        assert!(matches_query("Rana", "  ran "));
        assert!(!matches_query("Rana", " ran a"), "los espacios de dentro sí cuentan");
    }

    #[test]
    fn sin_resultados_el_mensaje_nombra_lo_buscado() {
        let m = no_results_message("  grulla ");
        assert!(m.contains("«grulla»"), "{m}");
        assert!(m.contains("Ningún proyecto"), "{m}");
    }

    // ---- Orden (T16.2) ----

    #[test]
    fn natural_cmp_compara_los_numeros_por_valor() {
        use std::cmp::Ordering::*;
        assert_eq!(natural_cmp("sin titulo 2", "sin titulo 10"), Less);
        assert_eq!(natural_cmp("sin titulo 10", "sin titulo 2"), Greater);
        assert_eq!(natural_cmp("a9z", "a10"), Less);
        assert_eq!(natural_cmp("a", "a1"), Less, "el prefijo va antes");
        assert_eq!(natural_cmp("abc", "abd"), Less);
        assert_eq!(natural_cmp("x", "x"), Equal);
        assert_eq!(natural_cmp("", "a"), Less);
    }

    #[test]
    fn natural_cmp_es_un_orden_total_aunque_los_ceros_empaten_en_valor() {
        use std::cmp::Ordering::*;
        // 02 y 2 valen lo mismo: el desempate es el texto, y es antisimétrico.
        assert_ne!(natural_cmp("a02", "a2"), Equal);
        assert_eq!(natural_cmp("a02", "a2"), natural_cmp("a2", "a02").reverse());
        assert_eq!(natural_cmp("a1b", "a01b").reverse(), natural_cmp("a01b", "a1b"));
        assert_eq!(natural_cmp("a007", "a8"), Less);
    }

    #[test]
    fn natural_cmp_no_desborda_con_numeros_enormes() {
        use std::cmp::Ordering::*;
        let enorme = "9".repeat(60);
        let mayor = format!("1{}", "0".repeat(60));
        assert_eq!(natural_cmp(&format!("p{enorme}"), &format!("p{mayor}")), Less);
        assert_eq!(natural_cmp(&format!("p{mayor}"), &format!("p{enorme}")), Greater);
    }

    fn con_creacion(id: ProjectId, name: &str, created: i64, modified: i64) -> ListedProject {
        let mut p = listed(id, name, modified, None);
        p.meta.created_at = UtcMillis(created);
        p
    }

    fn nombres_en(order: SortOrder, lista: &[ListedProject]) -> Vec<String> {
        names(&sorted_projects(lista, order))
    }

    #[test]
    fn por_nombre_sin_titulo_2_va_antes_que_sin_titulo_10() {
        let id = ids(4);
        let lista = [
            listed(id[0], "Sin título 10", 1, None),
            listed(id[1], "Sin título 2", 1, None),
            listed(id[2], "Sin título 1", 1, None),
            listed(id[3], "árbol", 1, None),
        ];
        assert_eq!(
            nombres_en(SortOrder::Name, &lista),
            ["árbol", "Sin título 1", "Sin título 2", "Sin título 10"],
            "sin mayúsculas ni acentos: «árbol» antes que «Sin»"
        );
    }

    #[test]
    fn por_nombre_ignora_mayusculas_y_acentos() {
        let id = ids(3);
        let lista = [
            listed(id[0], "barco", 1, None),
            listed(id[1], "Ávila", 1, None),
            listed(id[2], "Zorro", 1, None),
        ];
        assert_eq!(nombres_en(SortOrder::Name, &lista), ["Ávila", "barco", "Zorro"]);
    }

    #[test]
    fn por_creacion_lo_mas_nuevo_primero_y_modificado_sigue_siendo_el_de_siempre() {
        let id = ids(3);
        let lista = [
            con_creacion(id[0], "a", 100, 900),
            con_creacion(id[1], "b", 300, 100),
            con_creacion(id[2], "c", 200, 500),
        ];
        assert_eq!(nombres_en(SortOrder::Created, &lista), ["b", "c", "a"]);
        assert_eq!(nombres_en(SortOrder::Modified, &lista), ["a", "c", "b"]);
    }

    #[test]
    fn todos_los_ordenes_desempatan_por_id_y_dejan_fuera_la_papelera() {
        let id = ids(3);
        let lista = [
            con_creacion(id[2], "mismo", 5, 5),
            con_creacion(id[0], "mismo", 5, 5),
            listed(id[1], "fuera", 5, Some(9)),
        ];
        for order in SortOrder::ALL {
            let ordenados = sorted_projects(&lista, order);
            let got: Vec<_> = ordenados.iter().map(|p| p.meta.id).collect();
            assert_eq!(got, [id[0], id[2]], "{order:?}");
        }
    }

    #[test]
    fn el_orden_viaja_como_texto_y_lo_desconocido_es_el_de_siempre() {
        for order in SortOrder::ALL {
            assert_eq!(SortOrder::from_pref(Some(order.as_pref())), order);
            assert!(!order.label().is_empty());
        }
        assert_eq!(SortOrder::from_pref(None), SortOrder::Modified);
        assert_eq!(SortOrder::from_pref(Some("al_azar")), SortOrder::Modified);
        let mut etiquetas: Vec<_> = SortOrder::ALL.iter().map(|o| o.label()).collect();
        etiquetas.sort();
        etiquetas.dedup();
        assert_eq!(etiquetas.len(), 3, "etiquetas distintas");
    }

    // ---- Miniaturas perezosas (T16.3) ----

    const FILA: f32 = 150.0;

    #[test]
    fn el_recorte_visible_son_las_filas_que_cruzan_la_ventana() {
        // 4 columnas, ventana de 600 px = 4 filas exactas; sin margen.
        assert_eq!(visible_range(200, 4, FILA, 0.0, 600.0, 0.0), 0..16);
        // Desplazado media fila: cruza 5 filas (la 0 a medias y la 4 a medias).
        assert_eq!(visible_range(200, 4, FILA, 75.0, 600.0, 0.0), 0..20);
        // Desplazado 3 filas justas.
        assert_eq!(visible_range(200, 4, FILA, 450.0, 600.0, 0.0), 12..28);
    }

    #[test]
    fn el_margen_añade_una_pantalla_por_cada_lado_sin_salirse_de_la_lista() {
        // Con margen de una pantalla (600 px): 4 filas antes y 4 después.
        assert_eq!(visible_range(200, 4, FILA, 1500.0, 600.0, 600.0), 24..72);
        // Arriba no hay filas negativas ni se pasa del final.
        assert_eq!(visible_range(200, 4, FILA, 0.0, 600.0, 600.0), 0..32);
        assert_eq!(visible_range(200, 4, FILA, 7400.0, 600.0, 600.0), 180..200);
    }

    #[test]
    fn con_200_proyectos_solo_se_piden_visibles_mas_una_pantalla() {
        let r = visible_range(200, 4, FILA, 3000.0, 600.0, 600.0);
        assert!(r.len() <= (4 + 1 + 8) * 4, "{r:?}");
        assert!(r.len() < 200 / 3, "muchísimo menos que los 200: {r:?}");
        assert!(r.contains(&80), "lo visible está dentro (fila 20 = índice 80)");
    }

    #[test]
    fn casos_limite_no_entran_en_panico() {
        assert_eq!(visible_range(0, 4, FILA, 0.0, 600.0, 600.0), 0..0, "lista vacía");
        assert_eq!(
            visible_range(10, 0, FILA, 0.0, 600.0, 0.0),
            visible_range(10, 1, FILA, 0.0, 600.0, 0.0),
            "0 columnas se lee como 1"
        );
        assert_eq!(visible_range(10, 3, 0.0, 0.0, 600.0, 0.0), 0..10, "fila sin alto: todo");
        assert_eq!(visible_range(10, 3, FILA, -50.0, 600.0, 0.0), 0..10, "desplazamiento negativo");
        assert_eq!(visible_range(10, 3, FILA, 0.0, 0.0, 0.0), 0..0, "ventana sin alto: nada");
        assert_eq!(visible_range(10, 3, FILA, 1.0e9, 600.0, 0.0), 10..10, "pasado el final");
    }
}
