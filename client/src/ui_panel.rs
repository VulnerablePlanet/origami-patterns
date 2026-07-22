//! Panel de acciones on-screen y overlay de ayuda (Fase 4.4) como datos y
//! funciones PURAS.
//!
//! El pivot de Fase 4 relega la IA y los presets a asistencia opcional: cada
//! acción sigue existiendo pero debe ser descubrible con BOTONES visibles
//! (más su atajo) sin leer código. Este módulo define el catálogo de botones
//! del panel ([`PANEL_BUTTONS`]), el contenido estático del overlay de ayuda
//! ([`HELP_LINES`], tecla `H`) y el estado puro de visibilidad de ese overlay
//! ([`HelpOverlay`]) — todo testeable headless, sin Bevy.
//!
//! Contrato de "UN solo camino por acción": un botón NO reimplementa nada.
//! El adaptador de botones (`ui`) emite el [`UiAction`] pulsado como mensaje,
//! y el MISMO system de `app` que ya resolvía el atajo de teclado funde ambas
//! fuentes (tecla O botón) y las pasa por el MISMO predicado puro de
//! `input_map` (`generate_requested`, `candidate_cycle_delta`,
//! `predefined_shape_key`). El habilitado visual del botón "Generar" reutiliza
//! también ese predicado ([`generate_button_enabled`]): la política "no
//! duplicar peticiones en vuelo" tiene UNA definición, no dos.

use crate::input_map;

/// Acción de UI disparable tanto por botón on-screen como por su atajo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAction {
    /// Pedir candidatos nuevos al ai-service (tecla `G`, Fase 3.5).
    Generate,
    /// Candidato validado anterior (RePág / PageUp).
    CandidatePrev,
    /// Candidato validado siguiente (AvPág / PageDown).
    CandidateNext,
    /// Forma predefinida domo (tecla `1`).
    LoadDome,
    /// Forma predefinida puente (tecla `2`).
    LoadBridge,
    /// Play/pausa de la animación de plegado (Espacio).
    ToggleFoldPlayback,
    /// Entrar/salir del modo editor 2D de crease patterns (tecla `E`, 4.1).
    ToggleEditor,
    /// Simular en 3D el documento del editor (tecla Enter; renombrado en
    /// 6.3, mismo camino que el "Construir 3D" de 4.1): planarizar →
    /// validar → documento nuevo → vista 3D.
    BuildFromSketch,
    /// Herramienta SELECCIONAR del editor (tecla `S`, 6.3): click/rubber-band
    /// seleccionan, arrastrar mueve extremos o elementos.
    ToolSelect,
    /// Herramienta DIBUJAR del editor (tecla `D`, 6.3): el arrastre crea
    /// trazos con la pluma activa (comportamiento clásico de 4.1).
    ToolDraw,
    /// Herramienta AXIOMAS del editor (tecla `A`, 6.6): plegado por los
    /// axiomas de Huzita-Justin (O1–O7); cada click aporta un punto o recta y,
    /// al completar el axioma, se generan las líneas de REFERENCIA solución.
    ToolAxiom,
    /// Mostrar/ocultar el overlay de ayuda (tecla `H`).
    ToggleHelp,
}

impl UiAction {
    /// Todas las variantes, para poder verificar cobertura del panel en tests
    /// (Rust no genera esta lista sola sin derives externos).
    pub const ALL: [UiAction; 12] = [
        UiAction::Generate,
        UiAction::CandidatePrev,
        UiAction::CandidateNext,
        UiAction::LoadDome,
        UiAction::LoadBridge,
        UiAction::ToggleFoldPlayback,
        UiAction::ToggleEditor,
        UiAction::BuildFromSketch,
        UiAction::ToolSelect,
        UiAction::ToolDraw,
        UiAction::ToolAxiom,
        UiAction::ToggleHelp,
    ];
}

/// Especificación de un botón del panel: etiqueta visible (con su atajo entre
/// paréntesis, para que el atajo sea descubrible desde la propia UI) y la
/// acción que emite al pulsarse.
#[derive(Debug, Clone, Copy)]
pub struct ButtonSpec {
    pub label: &'static str,
    pub action: UiAction,
}

/// Catálogo del panel, en orden de pintado (de arriba abajo). Etiquetas en
/// ASCII puro a propósito: la fuente embebida de Bevy (`default_font`, subset
/// de Fira Mono) no cubre flechas (◀/▶) ni acentos, y un glifo ausente se
/// pinta como hueco — "< Candidato" es menos bonito pero siempre legible.
pub const PANEL_BUTTONS: &[ButtonSpec] = &[
    // El editor manual es el flujo PRINCIPAL desde el pivot de Fase 4: sus
    // dos acciones encabezan el panel; la IA y los presets quedan debajo.
    ButtonSpec { label: "Editor (E)", action: UiAction::ToggleEditor },
    ButtonSpec { label: "Simular en 3D (Enter)", action: UiAction::BuildFromSketch },
    ButtonSpec { label: "Seleccionar (S)", action: UiAction::ToolSelect },
    ButtonSpec { label: "Dibujar (D)", action: UiAction::ToolDraw },
    ButtonSpec { label: "Axiomas (A)", action: UiAction::ToolAxiom },
    ButtonSpec { label: "Generar (G)", action: UiAction::Generate },
    ButtonSpec { label: "< Candidato (RePag)", action: UiAction::CandidatePrev },
    ButtonSpec { label: "Candidato > (AvPag)", action: UiAction::CandidateNext },
    ButtonSpec { label: "Domo (1)", action: UiAction::LoadDome },
    ButtonSpec { label: "Puente (2)", action: UiAction::LoadBridge },
    ButtonSpec { label: "Plegar/Pausar (Espacio)", action: UiAction::ToggleFoldPlayback },
    ButtonSpec { label: "? Ayuda (H)", action: UiAction::ToggleHelp },
];

/// Habilitado visual del botón "Generar": EXACTAMENTE el mismo predicado que
/// decide si la tecla `G` dispara una petición
/// ([`input_map::generate_requested`] con la "tecla" pulsada), evaluado contra
/// el estado `Loading` de la inferencia. Si la política de "no duplicar
/// peticiones en vuelo" cambia allí, la UI la hereda sin tocar nada aquí.
pub fn generate_button_enabled(inference_loading: bool) -> bool {
    input_map::generate_requested(true, inference_loading)
}

/// Filtro del COMMAND PALETTE (Ctrl+K, 6.4): botones del catálogo cuya
/// etiqueta contiene la consulta (sin distinguir mayúsculas; consulta vacía
/// = catálogo entero). El palette es otra CARA del mismo catálogo: emite el
/// mismo `UiAction` que el botón/tecla — un camino por acción, como siempre.
pub fn palette_matches(query: &str) -> Vec<&'static ButtonSpec> {
    let q = query.trim().to_ascii_lowercase();
    PANEL_BUTTONS
        .iter()
        .filter(|spec| q.is_empty() || spec.label.to_ascii_lowercase().contains(&q))
        .collect()
}

/// Contenido estático del overlay de ayuda (tecla `H` o botón "?"), en ASCII
/// puro (ver [`PANEL_BUTTONS`]). Es la cara HUMANA del mapa de atajos; la
/// referencia técnica sigue siendo la tabla del doc-comment de `input_map`.
pub const HELP_LINES: &[&str] = &[
    "Atajos de teclado",
    "",
    "E             Modo editor 2D: disenar el crease pattern",
    "  D / S / A   Herramienta: Dibujar / Seleccionar / Axiomas",
    "  [Dibujar]",
    "  Arrastrar   BIzq dibuja un trazo (snap: rejilla con familias",
    "              H/V y diagonales 45, extremos, cruces, medios,",
    "              guias y angulos de 22.5)",
    "  Ctrl        Al dibujar: snapea a CUALQUIER punto de la linea",
    "              mas cercana (como ORIPA)",
    "  BDer        Borra el trazo cercano al cursor",
    "  M / V / X   Pluma montana (rojo) / valle (azul) / corte (ambar)",
    "  C           Cambia montana<->valle del trazo cercano",
    "  [Seleccionar]",
    "  Click       Selecciona (Ctrl anade/quita; vacio deselecciona)",
    "  Arrastrar   desde extremo: mueve el extremo; desde el trazo:",
    "              mueve la seleccion; desde vacio: rubber-band",
    "  BDer        Menu contextual (copiar, pegar, agrupar...)",
    "  Supr        Borra la seleccion",
    "  Ctrl+C/V/D  Copiar / pegar / duplicar la seleccion",
    "  [Restric.]  Con 1-2 elementos: anade restricciones (paralela,",
    "              perpendicular, angulo, longitud, coincidencia,",
    "              simetria). 'Resolver' ajusta la geometria; arrastrar",
    "              re-resuelve fijando lo arrastrado. Verde=OK, amarillo=",
    "              redundante, rojo=violada.",
    "  [Axiomas]   Elige O1..O7 en el panel; clic aporta punto o recta",
    "              (segun pida el axioma: puntos snapeados, rectas del",
    "              trazo/guia/borde mas cercano). Al completarse genera",
    "              la(s) REFERENCIA(s); Esc deshace el ultimo clic.",
    "  Enter       Simular en 3D (valida y carga el patron)",
    "  Ctrl+Z / Y  Deshacer / rehacer el dibujo",
    "  Rueda       Zoom al cursor; BCen arrastra = paneo; F reencuadra",
    "  Bordes      Arrastra desde la banda de regla para crear una GUIA",
    "              (snapeable; soltarla fuera del papel la elimina)",
    "  Ctrl+K      Paleta de comandos (todas las acciones, filtrables)",
    "  [Archivo]   Menu Archivo: Nuevo/Abrir/Guardar proyecto (.origami),",
    "              Importar/Exportar FOLD, Exportar SVG. En el navegador",
    "              exportar DESCARGA y abrir/importar es PEGAR el JSON.",
    "              Autoguardado cada 20s; al arrancar ofrece recuperarlo.",
    "  (en vivo)   Vertice verde: pliega plano en local (Kawasaki +",
    "              Maekawa + Big-Little-Big y crimp).",
    "              Rojo: viola Kawasaki (ningun M/V lo salva).",
    "              Ambar: pasa Kawasaki pero ese M/V no pliega plano.",
    "              Borde ambar: al trazado le falta cerrar (colgante).",
    "              OJO: el verde es LOCAL, vertice a vertice. Que todos",
    "              plieguen plano NO implica que el patron lo haga (eso",
    "              es NP-hard), ni que exista plegado rigido 1-GDL (solo",
    "              tiras lo certifican). Enter da el veredicto completo.",
    "",
    "ARRASTRA BIzq GIRA el modelo 3D hacia cualquier lado.",
    "              Sin modos y sin teclas: agarras y giras.",
    "Shift+BIzq    TRASLADA el modelo (pan).",
    "CLICK BIzq    Selecciona (pulsar y soltar SIN arrastrar).",
    "Ctrl+click    Anadir/quitar de la seleccion.",
    "",
    "G             Generar candidatos (IA, ai-service)",
    "RePag/AvPag   Candidato anterior / siguiente",
    "1 / 2         Forma predefinida: domo / puente",
    "Espacio       Play/pausa de la animacion de plegado",
    "Rueda         Plegar / desplegar (un frame por linea)",
    "Tab           Vista 3D <-> patron 2D",
    "Izq/Der       Retroceder / avanzar un frame",
    "Ctrl+Z / Y    Deshacer / rehacer",
    "F             Encuadrar seleccion (o el modelo)",
    "F1/F2/F3      Preset de input: Blender/Maya/CAD",
    "H             Mostrar/ocultar esta ayuda",
    "",
    "Camara: los presets NO se han tocado y siguen valiendo",
    "(BIzq/BCen/BDer = boton del raton)",
    "  Blender   orbita BCen (o Alt+BIzq), panea Shift+BCen",
    "  Maya      orbita Alt+BIzq, panea Alt/Shift+BCen, zoom Alt+BDer",
    "  CAD       orbita Shift+BCen, panea BCen",
    "  Ctrl+Rueda  zoom al cursor (todos los presets)",
];

/// Estado puro de visibilidad del overlay de ayuda. Nace oculto (la ayuda es
/// opcional, no un tutorial de arranque); `toggle` alterna.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HelpOverlay {
    visible: bool,
}

impl HelpOverlay {
    /// Alterna mostrado/oculto (tecla `H` o botón "?").
    pub fn toggle(&mut self) {
        self.visible = !self.visible;
    }

    /// `true` si el overlay debe estar visible este frame.
    pub fn is_visible(self) -> bool {
        self.visible
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA (4.4): cada acción de [`UiAction`] tiene EXACTAMENTE un botón
    /// en el panel — todas descubribles desde la UI, ninguna repetida. Es el
    /// contrato del pivot de Fase 4: ninguna función de IA/presets exige leer
    /// código para encontrarse.
    #[test]
    fn every_action_has_exactly_one_button() {
        for action in UiAction::ALL {
            let count = PANEL_BUTTONS.iter().filter(|b| b.action == action).count();
            assert_eq!(count, 1, "la acción {action:?} debe tener exactamente un botón");
        }
        assert_eq!(
            PANEL_BUTTONS.len(),
            UiAction::ALL.len(),
            "sin botones huérfanos fuera del catálogo de acciones"
        );
    }

    /// GARANTIZA: toda etiqueta anuncia su atajo entre paréntesis (el atajo es
    /// descubrible desde el propio botón) y es ASCII puro, igual que la ayuda
    /// (la fuente embebida `default_font` no cubre flechas ni acentos y un
    /// glifo ausente se pinta como hueco).
    #[test]
    fn labels_announce_shortcut_and_are_ascii() {
        for spec in PANEL_BUTTONS {
            assert!(
                spec.label.contains('(') && spec.label.ends_with(')'),
                "la etiqueta {:?} debe anunciar su atajo entre paréntesis",
                spec.label
            );
            assert!(spec.label.is_ascii(), "etiqueta no ASCII: {:?}", spec.label);
        }
        for line in HELP_LINES {
            assert!(line.is_ascii(), "línea de ayuda no ASCII: {line:?}");
        }
    }

    /// GARANTIZA (4.4): el habilitado del botón "Generar" ES el predicado de
    /// `input_map::generate_requested` — misma política de "no duplicar
    /// peticiones en vuelo", una sola definición. Habilitado sin petición en
    /// curso, deshabilitado con una `Loading` en vuelo.
    #[test]
    fn generate_button_mirrors_input_map_predicate() {
        for loading in [false, true] {
            assert_eq!(
                generate_button_enabled(loading),
                input_map::generate_requested(true, loading),
                "el botón y la tecla deben compartir el predicado (loading={loading})"
            );
        }
        assert!(generate_button_enabled(false), "sin petición en vuelo: habilitado");
        assert!(!generate_button_enabled(true), "con petición en vuelo: deshabilitado");
    }

    /// GARANTIZA (6.4): el palette filtra por subcadena sin distinguir
    /// mayúsculas, vacío devuelve el catálogo entero, y sin coincidencias
    /// devuelve vacío (nunca inventa acciones).
    #[test]
    fn palette_filters_the_catalog() {
        assert_eq!(palette_matches("").len(), PANEL_BUTTONS.len());
        let sim = palette_matches("SIMULAR");
        assert_eq!(sim.len(), 1);
        assert_eq!(sim[0].action, UiAction::BuildFromSketch);
        assert!(palette_matches("xyzzy").is_empty());
        let candidato = palette_matches("candidato");
        assert_eq!(candidato.len(), 2, "anterior y siguiente");
    }

    /// GARANTIZA: el overlay de ayuda nace oculto y `toggle` alterna ida y
    /// vuelta (H muestra, H de nuevo oculta).
    #[test]
    fn help_overlay_toggles() {
        let mut overlay = HelpOverlay::default();
        assert!(!overlay.is_visible(), "la ayuda nace oculta");
        overlay.toggle();
        assert!(overlay.is_visible(), "el primer toggle la muestra");
        overlay.toggle();
        assert!(!overlay.is_visible(), "el segundo toggle la oculta");
    }

    /// GARANTIZA: la ayuda menciona todos los atajos del panel y los globales
    /// (vista, frames, undo/redo, encuadre, presets de input y cámara) — si
    /// alguien añade una acción y olvida documentarla aquí, este test la echa
    /// en falta.
    #[test]
    fn help_covers_all_shortcuts() {
        let joined = HELP_LINES.join("\n");
        for needle in [
            "G", "RePag", "AvPag", "1 / 2", "Espacio", "Tab", "Izq/Der", "Ctrl+Z", "F1/F2/F3",
            "H", "Blender", "Maya", "CAD", "Rueda", "Ctrl+Rueda",
            // Modo editor 2D (4.1).
            "E ", "M / V", "Enter", "BDer", "montana",
            // Navegación 3D (5.8): el arrastre izquierdo GIRA, Shift traslada y
            // el click selecciona. Ya no se busca "P " ni "manita": la
            // herramienta mano se retiró porque paneaba (traslación) cuando lo
            // que se pedía era girar en 3D, y encima detrás de un modo. Lo que
            // la ayuda DEBE explicar ahora es cómo un mismo botón hace las dos
            // cosas sin modo, que es lo único no evidente del esquema nuevo.
            "GIRA", "Shift+BIzq", "CLICK BIzq", "Ctrl+click",
            // Validación en vivo (4.2): el overlay y su límite honesto deben
            // estar explicados en la ayuda.
            "Kawasaki", "Maekawa", "1-GDL",
        ] {
            assert!(joined.contains(needle), "falta {needle:?} en la ayuda");
        }
    }
}
