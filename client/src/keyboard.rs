//! Teclado y foco de la pantalla de proyectos (T19.1 / PM-UX-1 / PM-UX-3): TODO el
//! flujo se puede hacer sin ratón. Aquí vive la lógica PURA del recorrido; el pintado
//! solo traduce las teclas de egui a [`NavKey`] y ejecuta lo que esto decide.
//!
//! Analogía de obra: Tab recorre los «puestos» de la planta en orden fijo; las
//! flechas se mueven por la cuadrícula de tarjetas como un ascensor por plantas.

/// Una tecla de movimiento por la cuadrícula de tarjetas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavKey {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
}

/// A qué tarjeta lleva `key` desde la tarjeta `index` en una cuadrícula de `count`
/// tarjetas con `cols` columnas. Nunca se sale de la cuadrícula: en el borde se
/// queda donde está (no da la vuelta), salvo que no haya tarjeta justo debajo, en
/// cuyo caso `Down` baja a la última. Izquierda y derecha pasan de una fila a otra.
pub fn grid_move(index: usize, count: usize, cols: usize, key: NavKey) -> usize {
    if count == 0 {
        return 0;
    }
    let cols = cols.max(1);
    let last = count - 1;
    let at = index.min(last);
    match key {
        NavKey::Left => at.saturating_sub(1),
        NavKey::Right => (at + 1).min(last),
        NavKey::Up => {
            if at < cols {
                at
            } else {
                at - cols
            }
        }
        NavKey::Down => {
            if at + cols <= last {
                at + cols
            } else if at / cols < last / cols {
                last
            } else {
                at
            }
        }
        NavKey::Home => 0,
        NavKey::End => last,
    }
}

/// Tras quitar la tarjeta `removed` (de una lista que ahora tiene `remaining`
/// tarjetas), a cuál pasa el foco: la que ocupa su lugar y, si era la última, la
/// anterior. `None` si no queda ninguna (el foco va a «+ Nuevo proyecto»).
pub fn neighbor_after_removal(removed: usize, remaining: usize) -> Option<usize> {
    remaining.checked_sub(1).map(|last| removed.min(last))
}

/// Los puestos de la pantalla de proyectos que el pintado anota cuando tienen el foco.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stop {
    NewProject,
    Import,
    /// Solo escritorio.
    FolderSettings,
    Trash,
    Search,
    Sort,
    /// Una tarjeta, por posición en la lista.
    Card(usize),
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // Cuadrícula de 7 tarjetas en 3 columnas:
    //   0 1 2
    //   3 4 5
    //   6
    const COLS: usize = 3;
    const N: usize = 7;

    fn mv(i: usize, k: NavKey) -> usize {
        grid_move(i, N, COLS, k)
    }

    #[test]
    fn izquierda_y_derecha_recorren_la_fila_y_pasan_a_la_siguiente() {
        assert_eq!(mv(1, NavKey::Right), 2);
        assert_eq!(mv(2, NavKey::Right), 3, "al final de la fila sigue en la de abajo");
        assert_eq!(mv(4, NavKey::Left), 3);
        assert_eq!(mv(3, NavKey::Left), 2, "al principio de la fila vuelve a la de arriba");
    }

    #[test]
    fn no_se_sale_de_la_cuadricula_ni_da_la_vuelta() {
        assert_eq!(mv(0, NavKey::Left), 0);
        assert_eq!(mv(6, NavKey::Right), 6);
        assert_eq!(mv(1, NavKey::Up), 1, "en la primera fila Arriba se queda");
        assert_eq!(mv(6, NavKey::Down), 6);
        assert_eq!(grid_move(6, 8, 3, NavKey::Down), 6, "en la última fila Abajo no se mueve");
    }

    #[test]
    fn arriba_y_abajo_saltan_una_fila() {
        assert_eq!(mv(1, NavKey::Down), 4);
        assert_eq!(mv(4, NavKey::Up), 1);
        assert_eq!(mv(3, NavKey::Down), 6);
    }

    #[test]
    fn abajo_sin_tarjeta_justo_debajo_baja_a_la_ultima() {
        // 5 está en la fila 1, columna 2; debajo (fila 2, col 2) no hay tarjeta.
        assert_eq!(mv(5, NavKey::Down), 6);
        assert_eq!(mv(4, NavKey::Down), 6, "idem desde la columna 1");
    }

    #[test]
    fn inicio_y_fin() {
        assert_eq!(mv(4, NavKey::Home), 0);
        assert_eq!(mv(2, NavKey::End), 6);
    }

    #[test]
    fn casos_degenerados_no_hacen_panico() {
        assert_eq!(grid_move(0, 0, 3, NavKey::Right), 0, "sin tarjetas");
        assert_eq!(grid_move(5, 3, 0, NavKey::Down), 2, "cero columnas cuenta como una");
        assert_eq!(
            grid_move(9, 4, 2, NavKey::Left),
            2,
            "un índice fuera se acota antes de moverse"
        );
    }

    #[test]
    fn tras_quitar_una_tarjeta_el_foco_va_a_la_que_ocupa_su_lugar() {
        assert_eq!(neighbor_after_removal(2, 5), Some(2), "ocupa su lugar");
        assert_eq!(neighbor_after_removal(0, 4), Some(0));
        assert_eq!(neighbor_after_removal(4, 4), Some(3), "era la última: la anterior");
        assert_eq!(neighbor_after_removal(0, 0), None, "no queda ninguna");
    }

    /// El orden de Tab que debe seguir el pintado de la lista de proyectos (lo
    /// comprueba el test de pintado con teclas reales): de arriba abajo y las
    /// tarjetas al final. `desktop` añade «Carpeta de proyectos…».
    pub(crate) fn tab_order(desktop: bool, cards: usize) -> Vec<Stop> {
        let mut order = vec![Stop::NewProject, Stop::Import];
        if desktop {
            order.push(Stop::FolderSettings);
        }
        order.extend([Stop::Trash, Stop::Search, Stop::Sort]);
        order.extend((0..cards).map(Stop::Card));
        order
    }

    #[test]
    fn el_orden_de_tab_va_de_arriba_abajo_y_las_tarjetas_al_final() {
        let order = tab_order(true, 2);
        assert_eq!(order[0], Stop::NewProject);
        assert_eq!(order[2], Stop::FolderSettings);
        assert_eq!(order.last(), Some(&Stop::Card(1)));
        assert!(!tab_order(false, 0).contains(&Stop::FolderSettings), "la web no la tiene");
    }
}
