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
    let mut visible: Vec<&ListedProject> =
        projects.iter().filter(|p| p.meta.trashed_at.is_none()).collect();
    visible.sort_by(|a, b| {
        b.meta.modified_at.cmp(&a.meta.modified_at).then_with(|| a.meta.id.cmp(&b.meta.id))
    });
    visible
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
}
