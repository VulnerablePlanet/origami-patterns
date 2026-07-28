//! FASES del diseño: árbol → patrón → 3D (Fase 8.10).
//!
//! # El error que corrige
//!
//! El árbol entró como una HERRAMIENTA más, hermana de la pluma y los axiomas.
//! Está mal, y se notaba al usarlo: el panel quedaba estrecho y el patrón
//! estorbaba mientras se dibujaba el muñeco. Un martillo y un destornillador son
//! hermanos; «describir la forma» y «trazar un pliegue» NO lo son — uno va antes
//! que el otro y produce su entrada.
//!
//! ```text
//! ① ÁRBOL    describes la FORMA        →  el motor deriva el patrón
//! ② PATRÓN   ajustas los PLIEGUES      →  validación, cortes, constraints
//! ③ 3D       lo pliegas                →  rígido si puede, física si no
//! ```
//!
//! Cuando el modelo de datos no refleja la secuencia real del trabajo, ninguna
//! cantidad de pintura arregla la UI.
//!
//! # Contrato con el resto
//!
//! Esta fase es la ÚNICA fuente de verdad de «dónde estoy». El viejo booleano
//! «¿editor 2D?» pasa a DERIVARSE de aquí ([`DesignStage::is_editor`]), no a
//! convivir con él: dos fuentes para el mismo hecho es como se acaba con una
//! pantalla que dice una cosa y un atajo que hace otra.
//!
//! Módulo PURO: sin Bevy, sin egui.

/// En qué fase del diseño está el usuario.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DesignStage {
    /// Se dibuja el MUÑECO DE PALOS. El patrón se atenúa: está ahí de
    /// referencia (ver dónde caerán las puntas) pero no compite por la atención
    /// ni por el ratón.
    Tree,
    /// Se ajustan los PLIEGUES. Es donde vivía el editor entero hasta ahora, y
    /// sigue siendo la fase por defecto: un usuario que abre la app a trazar
    /// líneas no debe tropezar con un árbol que no ha pedido.
    #[default]
    Pattern,
    /// Vista 3D. No es una fase «aparte del editor»: es el final del mismo
    /// camino, y por eso está en la misma barra.
    Viewer,
}

/// Opacidad de lo que NO es el foco de la fase. No se oculta del todo a
/// propósito: ver el patrón mientras dibujas el árbol es lo que te dice si las
/// puntas caen donde quieres.
pub const DIMMED_ALPHA: f32 = 0.22;

impl DesignStage {
    /// Las tres, en el orden del trabajo. Es el orden de la barra.
    pub const ORDER: [DesignStage; 3] =
        [DesignStage::Tree, DesignStage::Pattern, DesignStage::Viewer];

    /// ¿Estamos en el lienzo 2D? El viejo `EditorModeRes(bool)` se DERIVA de
    /// aquí en vez de mantenerse en paralelo.
    pub fn is_editor(self) -> bool {
        matches!(self, DesignStage::Tree | DesignStage::Pattern)
    }

    /// Posición en la barra (0..3), para pintarla y para saber qué queda.
    pub fn index(self) -> usize {
        match self {
            DesignStage::Tree => 0,
            DesignStage::Pattern => 1,
            DesignStage::Viewer => 2,
        }
    }

    /// Etiqueta ASCII (la fuente embebida de Bevy no cubre acentos y un glifo
    /// ausente se pinta como hueco — mismo criterio que el resto de la UI).
    pub fn label(self) -> &'static str {
        match self {
            DesignStage::Tree => "1. Arbol",
            DesignStage::Pattern => "2. Patron",
            DesignStage::Viewer => "3. Plegar 3D",
        }
    }

    /// Qué se hace aquí, en una línea. Se pinta bajo la barra: la secuencia deja
    /// de ser algo que el usuario tiene que adivinar.
    pub fn hint(self) -> &'static str {
        match self {
            DesignStage::Tree => {
                "Dibuja la FORMA: una punta por cada solapa. El motor derivara el patron."
            }
            DesignStage::Pattern => "Ajusta los pliegues: pluma, cortes, axiomas, capas.",
            DesignStage::Viewer => "Pliega el patron. Rueda para plegar a tu ritmo.",
        }
    }

    /// La siguiente fase; la última se queda donde está (avanzar desde el final
    /// no da la vuelta: el usuario esperaría volver al principio y perdería su
    /// sitio).
    pub fn next(self) -> DesignStage {
        match self {
            DesignStage::Tree => DesignStage::Pattern,
            DesignStage::Pattern => DesignStage::Viewer,
            DesignStage::Viewer => DesignStage::Viewer,
        }
    }

    /// La anterior; la primera se queda donde está.
    pub fn prev(self) -> DesignStage {
        match self {
            DesignStage::Tree => DesignStage::Tree,
            DesignStage::Pattern => DesignStage::Tree,
            DesignStage::Viewer => DesignStage::Pattern,
        }
    }

    /// Opacidad con la que pintar el ÁRBOL en esta fase.
    pub fn tree_alpha(self) -> f32 {
        match self {
            DesignStage::Tree => 1.0,
            DesignStage::Pattern => DIMMED_ALPHA,
            DesignStage::Viewer => 0.0,
        }
    }

    /// Opacidad con la que pintar el PATRÓN en el lienzo 2D.
    pub fn pattern_alpha(self) -> f32 {
        match self {
            DesignStage::Tree => DIMMED_ALPHA,
            DesignStage::Pattern => 1.0,
            DesignStage::Viewer => 0.0,
        }
    }

    /// ¿Responde el PATRÓN al ratón en esta fase?
    ///
    /// Atenuar sin quitar el picking sería lo peor de las dos opciones: ves algo
    /// apagado que aun así te roba el click. Lo que está atenuado no se toca.
    pub fn pattern_is_interactive(self) -> bool {
        matches!(self, DesignStage::Pattern)
    }

    /// ¿Responde el ÁRBOL al ratón en esta fase?
    pub fn tree_is_interactive(self) -> bool {
        matches!(self, DesignStage::Tree)
    }
}

/// La fase actual MÁS la memoria de a dónde volver desde el visor.
///
/// Esa memoria no es estado duplicado: es información que no se puede deducir.
/// Volviendo de 3D hay que saber si estabas describiendo la forma o ajustando
/// pliegues, y sin guardarlo el usuario aterriza siempre en el mismo sitio y
/// pierde el suyo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageFlow {
    current: DesignStage,
    last_editor: DesignStage,
}

impl Default for StageFlow {
    fn default() -> Self {
        StageFlow { current: DesignStage::default(), last_editor: DesignStage::default() }
    }
}

impl StageFlow {
    pub fn current(&self) -> DesignStage {
        self.current
    }

    /// Ir a una fase concreta (click en la barra, atajo).
    pub fn go(&mut self, to: DesignStage) {
        if to.is_editor() {
            self.last_editor = to;
        }
        self.current = to;
    }

    /// Salir al visor 3D recordando desde dónde.
    pub fn to_viewer(&mut self) {
        self.go(DesignStage::Viewer);
    }

    /// Volver del visor a la fase de edición en la que se estaba.
    pub fn back_to_editor(&mut self) {
        self.current = self.last_editor;
    }

    /// Alternar 2D/3D (la tecla `E` de siempre).
    pub fn toggle_viewer(&mut self) {
        if self.current == DesignStage::Viewer {
            self.back_to_editor();
        } else {
            self.to_viewer();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_order_matches_the_real_sequence_of_work() {
        let labels: Vec<usize> = DesignStage::ORDER.iter().map(|s| s.index()).collect();
        assert_eq!(labels, vec![0, 1, 2], "la barra va arbol -> patron -> 3D");
    }

    #[test]
    fn the_editor_flag_is_derived_not_kept_in_parallel() {
        assert!(DesignStage::Tree.is_editor());
        assert!(DesignStage::Pattern.is_editor());
        assert!(!DesignStage::Viewer.is_editor(), "el visor 3D no es lienzo 2D");
    }

    /// El defecto importa: quien abre la app a trazar líneas no debe tropezar
    /// con un árbol que no ha pedido.
    #[test]
    fn the_default_stage_is_the_pattern() {
        assert_eq!(DesignStage::default(), DesignStage::Pattern);
    }

    #[test]
    fn stepping_past_the_ends_stays_put_instead_of_wrapping() {
        assert_eq!(DesignStage::Viewer.next(), DesignStage::Viewer);
        assert_eq!(DesignStage::Tree.prev(), DesignStage::Tree);
    }

    #[test]
    fn next_and_prev_are_inverses_in_the_middle() {
        for s in DesignStage::ORDER {
            if s != DesignStage::Viewer {
                assert_eq!(s.next().prev(), s, "ida y vuelta desde {s:?}");
            }
        }
    }

    /// EL contrato de la fase: exactamente una cosa tiene el foco, y lo que no
    /// lo tiene NO roba el ratón. Atenuar y seguir capturando clicks sería lo
    /// peor de ambos mundos.
    #[test]
    fn exactly_one_layer_is_focused_and_the_dimmed_one_never_steals_the_mouse() {
        for s in DesignStage::ORDER {
            let focused = [s.tree_alpha() == 1.0, s.pattern_alpha() == 1.0];
            let focused_count = focused.iter().filter(|f| **f).count();
            assert!(focused_count <= 1, "{s:?} pone el foco en dos sitios a la vez");

            if s.tree_alpha() < 1.0 {
                assert!(!s.tree_is_interactive(), "{s:?}: el arbol atenuado roba el raton");
            }
            if s.pattern_alpha() < 1.0 {
                assert!(!s.pattern_is_interactive(), "{s:?}: el patron atenuado roba el raton");
            }
        }
    }

    /// En 3D no hay lienzo 2D que pintar: ninguna de las dos capas se dibuja.
    #[test]
    fn the_viewer_paints_neither_canvas_layer() {
        assert_eq!(DesignStage::Viewer.tree_alpha(), 0.0);
        assert_eq!(DesignStage::Viewer.pattern_alpha(), 0.0);
    }

    /// Volver de 3D te devuelve DONDE ESTABAS. Sin esto, quien está describiendo
    /// la forma y va a ver cómo pliega, vuelve a la fase de pliegues y tiene que
    /// buscarse la vida para retomar el árbol.
    #[test]
    fn coming_back_from_the_viewer_lands_where_you_left() {
        let mut flow = StageFlow::default();
        flow.go(DesignStage::Tree);
        flow.to_viewer();
        assert_eq!(flow.current(), DesignStage::Viewer);

        flow.back_to_editor();

        assert_eq!(flow.current(), DesignStage::Tree, "volvio a la fase equivocada");
    }

    #[test]
    fn the_viewer_is_never_remembered_as_a_place_to_come_back_to() {
        let mut flow = StageFlow::default();
        flow.go(DesignStage::Pattern);
        flow.go(DesignStage::Viewer);
        // Un segundo salto al visor no puede convertirlo en «la fase de edición
        // anterior»: se quedaría atrapado ahí.
        flow.go(DesignStage::Viewer);

        flow.back_to_editor();

        assert_eq!(flow.current(), DesignStage::Pattern);
    }

    #[test]
    fn toggling_the_viewer_is_symmetric() {
        let mut flow = StageFlow::default();
        flow.go(DesignStage::Tree);

        flow.toggle_viewer();
        assert_eq!(flow.current(), DesignStage::Viewer);
        flow.toggle_viewer();
        assert_eq!(flow.current(), DesignStage::Tree);
    }

    #[test]
    fn every_stage_says_what_it_is_for_in_plain_ascii() {
        for s in DesignStage::ORDER {
            assert!(s.label().is_ascii(), "etiqueta no ASCII: {:?}", s.label());
            assert!(s.hint().is_ascii(), "pista no ASCII: {:?}", s.hint());
            assert!(!s.hint().is_empty(), "{s:?} no explica para que sirve");
        }
    }
}
