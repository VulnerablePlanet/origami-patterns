//! Panel de acciones on-screen y overlay de ayuda (Fase 4.4) como datos y
//! funciones PURAS.
//!
//! El pivot de Fase 4 relega la IA y los presets a asistencia opcional: cada
//! acción sigue existiendo pero debe ser descubrible con BOTONES visibles
//! (más su atajo) sin leer código. Este módulo define el catálogo de botones
//! del panel ([`ACTION_CATALOG`]), el contenido estático del overlay de ayuda
//! ([`HELP_LINES`], tecla `?`) y el estado puro de visibilidad de ese overlay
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
    /// Herramienta MANO del editor (tecla `H`): el botón izquierdo mueve el
    /// papel desde cualquier sitio. Sustituye a la manito automática fuera del
    /// papel; ver `input_map::editor_hand_active`.
    ToolHand,
    /// Ir a la FASE ÁRBOL (tecla `T`, 8.10): describir la FORMA con un muñeco de
    /// palos, del que el motor DERIVA un patrón que pliega por construcción.
    ///
    /// Es una FASE y no una herramienta, y la diferencia importa: entró como
    /// hermana de la pluma y se notaba al usarlo —el panel estrecho, el patrón
    /// estorbando—. «Describir la forma» va ANTES que «trazar un pliegue» y
    /// produce su entrada; no son hermanas.
    StageTree,
    /// Ir a la FASE PATRÓN (tecla `P`): ajustar los pliegues con la pluma, los
    /// cortes, los axiomas y las capas.
    StagePattern,
    /// DISEÑAR el patrón a partir del boceto de árbol (8.10). Es la acción que
    /// cruza el puente: del muñeco de palos al crease pattern, por el camino
    /// completo de Lang (empaquetado → polígonos activos → molécula universal).
    DesignFromTree,
    /// (RE)INICIA la física del papel sobre el patrón que se está viendo (tecla
    /// `F5`): lo deja plano y listo para plegar con la rueda. No alterna: apagarla
    /// dejaba a la vista el modelo rígido ANTERIOR, que con un patrón sin
    /// trayectoria 1-GDL nunca se actualiza.
    SimulatePhysics,
    /// Plegar el documento del editor por FÍSICA (tecla `F6`, Fase 8.9): para
    /// patrones que NO tienen trayectoria rígida 1-GDL —el origami complejo no
    /// la tiene— y que por tanto «Simular en 3D» rechaza. Aproximado por
    /// definición: relaja hacia los ángulos objetivo, no certifica nada.
    FoldPhysics,
    /// Traer el patrón que se está viendo en 3D al EDITOR como documento
    /// editable (`Ctrl+E`). Cierra el círculo que faltaba: hasta ahora el editor
    /// solo iba hacia el 3D, así que un preset, un candidato de la IA o un FOLD
    /// importado no se podían modificar — había que empezar de cero cada vez.
    EditCurrentPattern,
    /// Deshacer el último cambio (`Ctrl+Z`). Actúa sobre el historial de la
    /// vista ACTIVA: el del documento en el editor 2D, el del plegado en 3D.
    Undo,
    /// Rehacer (`Ctrl+Y` o `Ctrl+Shift+Z`).
    Redo,
    /// Mostrar/ocultar el overlay de ayuda (tecla `?`).
    ToggleHelp,
}

impl UiAction {
    /// Todas las variantes, para poder verificar cobertura del panel en tests
    /// (Rust no genera esta lista sola sin derives externos).
    pub const ALL: [UiAction; 21] = [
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
        UiAction::ToolHand,
        UiAction::StageTree,
        UiAction::StagePattern,
        UiAction::DesignFromTree,
        UiAction::SimulatePhysics,
        UiAction::FoldPhysics,
        UiAction::EditCurrentPattern,
        UiAction::Undo,
        UiAction::Redo,
        UiAction::ToggleHelp,
    ];
}

/// Especificación de un botón del panel: etiqueta visible (con su atajo entre
/// paréntesis, para que el atajo sea descubrible desde la propia UI) y la
/// acción que emite al pulsarse, y la SUPERFICIE primaria donde se expone
/// (7.3): la barra compacta o un menú. El command palette (Ctrl+K) es una cara
/// transversal del catálogo entero, independiente de la superficie.
#[derive(Debug, Clone, Copy)]
pub struct ButtonSpec {
    pub label: &'static str,
    pub action: UiAction,
    pub surface: Surface,
}

/// Superficie primaria de una acción (7.3): dónde vive su control «a la mano».
/// Cada acción tiene EXACTAMENTE una (contrato del test, heredero de 4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// Barra compacta superior: lo esencial del flujo (2D/3D, herramientas,
    /// Simular en 3D, plegado).
    Toolbar,
    /// Menú «IA»: generación por IA y formas predefinidas.
    Ia,
    /// Menú «Ayuda».
    Ayuda,
    /// Panel lateral del EDITOR. Las herramientas (Seleccionar/Dibujar/Axiomas)
    /// viven ahí y SOLO ahí: repetirlas en la barra superior era ruido — el
    /// panel ya las muestra con su estado activo, junto a la pluma y las capas.
    EditorPanel,
}

/// Catálogo de acciones (7.3, antes `PANEL_BUTTONS`). Etiquetas en ASCII puro a
/// propósito: la fuente embebida de Bevy (`default_font`, subset de Fira Mono)
/// no cubre flechas (◀/▶) ni acentos, y un glifo ausente se pinta como hueco.
/// El orden es el de pintado dentro de cada superficie.
pub const ACTION_CATALOG: &[ButtonSpec] = &[
    // Historial PRIMERO (extremo izquierdo de la barra): deshacer es la red de
    // seguridad del dibujo, y tenerla a la vista invita a experimentar.
    ButtonSpec { label: "Deshacer (Ctrl+Z)", action: UiAction::Undo, surface: Surface::Toolbar },
    ButtonSpec { label: "Rehacer (Ctrl+Y)", action: UiAction::Redo, surface: Surface::Toolbar },
    // Barra compacta: el flujo principal del editor, siempre a la mano.
    ButtonSpec {
        label: "Editor 2D/3D (E)",
        action: UiAction::ToggleEditor,
        surface: Surface::Toolbar,
    },
    ButtonSpec {
        label: "Seleccionar (S)",
        action: UiAction::ToolSelect,
        surface: Surface::EditorPanel,
    },
    ButtonSpec { label: "Dibujar (D)", action: UiAction::ToolDraw, surface: Surface::EditorPanel },
    ButtonSpec { label: "Axiomas (A)", action: UiAction::ToolAxiom, surface: Surface::EditorPanel },
    ButtonSpec { label: "Mano (H)", action: UiAction::ToolHand, surface: Surface::EditorPanel },
    ButtonSpec { label: "Arbol (T)", action: UiAction::StageTree, surface: Surface::EditorPanel },
    ButtonSpec {
        label: "Patron (P)",
        action: UiAction::StagePattern,
        surface: Surface::EditorPanel,
    },
    ButtonSpec {
        label: "Generar patron (Shift+T)",
        action: UiAction::DesignFromTree,
        surface: Surface::EditorPanel,
    },
    ButtonSpec {
        label: "Simular en 3D (Enter)",
        action: UiAction::BuildFromSketch,
        surface: Surface::Toolbar,
    },
    ButtonSpec {
        label: "Plegar fisica (F6)",
        action: UiAction::FoldPhysics,
        surface: Surface::Toolbar,
    },
    ButtonSpec {
        label: "Editar patron (Ctrl+E)",
        action: UiAction::EditCurrentPattern,
        surface: Surface::Toolbar,
    },
    ButtonSpec {
        label: "Plegar/Pausar (Espacio)",
        action: UiAction::ToggleFoldPlayback,
        surface: Surface::Toolbar,
    },
    ButtonSpec {
        label: "Reiniciar fisica (F5)",
        action: UiAction::SimulatePhysics,
        surface: Surface::Toolbar,
    },
    // Menú IA: la generación y los presets ceden espacio de pantalla al papel.
    ButtonSpec { label: "Generar (G)", action: UiAction::Generate, surface: Surface::Ia },
    ButtonSpec {
        label: "< Candidato (RePag)",
        action: UiAction::CandidatePrev,
        surface: Surface::Ia,
    },
    ButtonSpec {
        label: "Candidato > (AvPag)",
        action: UiAction::CandidateNext,
        surface: Surface::Ia,
    },
    ButtonSpec { label: "Domo (1)", action: UiAction::LoadDome, surface: Surface::Ia },
    ButtonSpec { label: "Puente (2)", action: UiAction::LoadBridge, surface: Surface::Ia },
    // Menú Ayuda.
    ButtonSpec { label: "? Ayuda (?)", action: UiAction::ToggleHelp, surface: Surface::Ayuda },
];

/// ¿Hay IA en este build? (endpoint de inferencia resuelto). Con `false`
/// desaparecen el botón `Generate`, su entrada del palette y la línea `G` de
/// la ayuda (spec `inference-availability`).
pub fn ai_available() -> bool {
    crate::app::build_inference_endpoint().is_some()
}

/// ¿Se muestra esta entrada del catálogo? Solo `Generate` depende de la IA.
fn visible_with(spec: &ButtonSpec, ai: bool) -> bool {
    ai || spec.action != UiAction::Generate
}

/// Entradas del catálogo de una superficie dada, en orden (7.3), con la IA
/// del build actual.
pub fn actions_in(surface: Surface) -> impl Iterator<Item = &'static ButtonSpec> {
    actions_in_with(surface, ai_available())
}

/// [`actions_in`] con la disponibilidad de IA explícita (pura, testeable).
pub fn actions_in_with(surface: Surface, ai: bool) -> impl Iterator<Item = &'static ButtonSpec> {
    ACTION_CATALOG.iter().filter(move |s| s.surface == surface && visible_with(s, ai))
}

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
    palette_matches_with(query, ai_available())
}

/// [`palette_matches`] con la disponibilidad de IA explícita (pura).
pub fn palette_matches_with(query: &str, ai: bool) -> Vec<&'static ButtonSpec> {
    let q = query.trim().to_ascii_lowercase();
    ACTION_CATALOG
        .iter()
        .filter(|spec| visible_with(spec, ai))
        .filter(|spec| q.is_empty() || spec.label.to_ascii_lowercase().contains(&q))
        .collect()
}

/// Líneas de la ayuda del build actual (sin la línea `G` si no hay IA).
pub fn help_lines() -> Vec<&'static str> {
    help_lines_with(ai_available())
}

/// [`help_lines`] con la disponibilidad de IA explícita (pura).
pub fn help_lines_with(ai: bool) -> Vec<&'static str> {
    HELP_LINES.iter().copied().filter(|l| ai || !l.starts_with("G  ")).collect()
}

/// Contenido estático del overlay de ayuda (tecla o botón `?`), en ASCII
/// puro (ver [`ACTION_CATALOG`]). Es la cara HUMANA del mapa de atajos; la
/// referencia técnica sigue siendo la tabla del doc-comment de `input_map`.
pub const HELP_LINES: &[&str] = &[
    "Atajos de teclado",
    "",
    "E             Modo editor 2D: disenar el crease pattern",
    "  D / S / A   Herramienta: Dibujar / Seleccionar / Axiomas",
    "  T           ARBOL: describes la FORMA con un muneco de palos y el",
    "              motor DERIVA el patron. Una punta = una solapa. El",
    "              patron queda atenuado y no roba el raton mientras tanto.",
    "  P           Vuelve a los pliegues (lo mismo que elegir una",
    "              herramienta o una pluma)",
    "  [Dibujar]",
    "  Arrastrar   BIzq dibuja un trazo (snap: rejilla con familias",
    "              H/V y diagonales 45, extremos, cruces, medios,",
    "              guias y angulos de 22.5)",
    "  Ctrl        Al dibujar: snapea a CUALQUIER punto de la linea",
    "              mas cercana (como ORIPA)",
    "  BDer        Borra el trazo cercano al cursor",
    "  M / V / X   Pluma montana / valle / corte. Elegir pluma ACTIVA la",
    "              herramienta Dibujar: pulsas y ya puedes trazar.",
    "  [Corte]     Son TIJERAS: recorta el papel de BORDE A BORDE y se queda",
    "              el trozo mayor, asi un cuadrado llega a ser rombo u octagono.",
    "              Un trazo que NO cruza el papel se rechaza con aviso (no deja",
    "              linea). Ctrl+Z deshace el recorte; 'Empezar de cero' deja",
    "              la hoja cuadrada en blanco (borra recortes, trazos y guias).",
    "  C           Cambia montana<->valle del trazo cercano",
    "  [Fase Arbol]  Una punta del muneco = una solapa del modelo.",
    "  Click       En vacio: nueva punta desde el nodo blanco (o el 1o).",
    "              Sobre un nodo: seleccionarlo. Arrastrar: moverlo.",
    "  Supr        Borra el nodo seleccionado (solo puntas: borrar una",
    "              union partiria el muneco)",
    "  Shift+T     GENERAR el patron: empaqueta las puntas y rellena con la molecula universal.",
    "              y rellena con la molecula universal. La escala hallada",
    "              es COTA INFERIOR: el empaquetado optimo es NP-duro.",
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
    "  [Axiomas]   Elige O1..O7, Incentro o por Valor en el panel; clic",
    "              aporta punto o recta (segun pida: puntos snapeados,",
    "              rectas del trazo/guia/borde mas cercano). Modo de",
    "              salida: Referencia o crease Montana/Valle. Al",
    "              completarse genera la construccion; Esc deshace.",
    "  Enter       Pasa el patron a 3D: rigido certificado si pliega 1-GDL, y",
    "              si no por FISICA. Entra SIN plegar: la rueda pliega a mano y",
    "              Espacio anima.",
    "  F6          Plegar por FISICA: aproximado, pero pliega patrones sin",
    "              trayectoria rigida (el origami complejo no la tiene)",
    "  Ctrl+Z / Y  Deshacer / rehacer el dibujo",
    "  Rueda       Zoom al cursor",
    "  H           Herramienta MANO: el boton izquierdo mueve el papel",
    "              desde cualquier sitio (como en Figma/Illustrator).",
    "  ESPACIO+BIzq  Mano TEMPORAL mientras Espacio este pulsado; tambien",
    "              BCen. Mientras tanto NINGUNA herramienta dibuja.",
    "  F           Reencuadra el papel (y lo endereza)",
    "  R / Shift+R Gira la VISTA 15 grados en un sentido o en el otro (panel",
    "              del papel: botones de giro y 0 grados para enderezar).",
    "  Bordes      Arrastra desde la banda de regla para crear una GUIA",
    "              (snapeable; soltarla fuera del papel la elimina)",
    "  Ctrl+K      Paleta de comandos (todas las acciones, filtrables)",
    "  [Archivo]   Menu Archivo: Nuevo/Abrir/Guardar proyecto (.origami),",
    "              Importar patron (FOLD, .cp de ORIPA, SVG o PNG de rejilla),",
    "              exportar FOLD,",
    "              y exportar el PATRON a PDF,",
    "              imagen PNG o SVG. Cada uno pide PERFIL: 'Color' es la",
    "              leyenda de ORIPA (montana roja, valle azul, borde y",
    "              corte negros); 'Impresion' va todo en negro con el valle",
    "              discontinuo, lo unico que sobrevive a una laser B/N.",
    "              El PDF lleva leyenda y la ESCALA impresa en mm: imprime",
    "              al 100% (sin ajuste de pagina) y el tamano se respeta.",
    "              En el navegador exportar DESCARGA y abrir/importar es",
    "              PEGAR el JSON.",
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
    "[Menu IA]     Generar, candidatos y presets viven en el menu IA",
    "              (fuera del papel); tambien por atajo:",
    "G             Generar candidatos (IA, ai-service)",
    "RePag/AvPag   Candidato anterior / siguiente",
    "1 / 2         Forma predefinida: domo / puente",
    "Espacio       Play/pausa de la animacion de plegado (rigida o fisica)",
    "F5            Simular fisica del papel (relajacion elastica con",
    "              energias de estiramiento/flexion y colision continua)",
    "Rueda         Plegar / desplegar a mano (trayectoria rigida o fisica)",
    "Tab           Vista 3D <-> patron 2D",
    "Ctrl+E        Traer el patron que se ve en 3D al EDITOR para modificarlo",
    "              (presets, candidatos de la IA y patrones importados)",
    "Izq/Der       Retroceder / avanzar un frame",
    "Ctrl+Z / Y    Deshacer / rehacer",
    "F             Encuadrar seleccion (o el modelo)",
    "F1/F2/F3      Preset de input: Blender/Maya/CAD",
    "?             Mostrar/ocultar esta ayuda",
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
    /// Alterna mostrado/oculto (tecla o botón `?`).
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

    /// GARANTIZA (4.4 → 7.3): cada acción de [`UiAction`] tiene EXACTAMENTE una
    /// SUPERFICIE primaria (barra o menú) — todas descubribles desde la UI,
    /// ninguna repetida. El contrato del pivot de Fase 4 sobrevive al cambio de
    /// layout: una acción, un control «a la mano».
    #[test]
    fn every_action_has_exactly_one_surface() {
        for action in UiAction::ALL {
            let count = ACTION_CATALOG.iter().filter(|b| b.action == action).count();
            assert_eq!(count, 1, "la acción {action:?} debe tener exactamente una superficie");
        }
        assert_eq!(
            ACTION_CATALOG.len(),
            UiAction::ALL.len(),
            "sin acciones huérfanas fuera del catálogo"
        );
    }

    /// GARANTIZA: toda etiqueta anuncia su atajo entre paréntesis (el atajo es
    /// descubrible desde el propio botón) y es ASCII puro, igual que la ayuda
    /// (la fuente embebida `default_font` no cubre flechas ni acentos y un
    /// glifo ausente se pinta como hueco).
    #[test]
    fn labels_announce_shortcut_and_are_ascii() {
        for spec in ACTION_CATALOG {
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
        assert_eq!(palette_matches("").len(), ACTION_CATALOG.len());
        let sim = palette_matches("SIMULAR");
        assert_eq!(sim.len(), 1);
        assert_eq!(sim[0].action, UiAction::BuildFromSketch);
        assert!(palette_matches("xyzzy").is_empty());
        let candidato = palette_matches("candidato");
        assert_eq!(candidato.len(), 2, "anterior y siguiente");
    }

    /// GARANTIZA (4.3): sin IA no queda el botón `Generate` en ninguna
    /// superficie ni en el palette; con IA el catálogo sigue entero.
    #[test]
    fn sin_ia_el_catalogo_no_ofrece_generar() {
        let con_ia: Vec<_> = actions_in_with(Surface::Ia, true).map(|s| s.action).collect();
        let sin_ia: Vec<_> = actions_in_with(Surface::Ia, false).map(|s| s.action).collect();
        assert!(con_ia.contains(&UiAction::Generate));
        assert!(!sin_ia.contains(&UiAction::Generate), "el botón Generar desaparece");
        assert_eq!(con_ia.len(), sin_ia.len() + 1, "solo desaparece Generar");
        assert!(palette_matches_with("generar", true)
            .iter()
            .any(|s| s.action == UiAction::Generate));
        assert!(
            palette_matches_with("generar", false).iter().all(|s| s.action != UiAction::Generate),
            "el palette tampoco puede emitir Generate"
        );
        assert_eq!(palette_matches_with("", false).len(), ACTION_CATALOG.len() - 1);
    }

    /// GARANTIZA (4.3): la línea `G` de la ayuda solo existe con IA.
    #[test]
    fn sin_ia_la_ayuda_no_menciona_la_tecla_g() {
        let linea_g = |ai| help_lines_with(ai).iter().any(|l| l.starts_with("G  "));
        assert!(linea_g(true));
        assert!(!linea_g(false), "sin IA no se anuncia un atajo que no hace nada");
        assert_eq!(help_lines_with(true).len(), HELP_LINES.len());
        assert_eq!(help_lines_with(false).len(), HELP_LINES.len() - 1);
    }

    /// GARANTIZA: el overlay de ayuda nace oculto y `toggle` alterna ida y
    /// vuelta (`?` muestra, `?` de nuevo oculta).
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
            "G",
            "RePag",
            "AvPag",
            "1 / 2",
            "Espacio",
            "Tab",
            "Izq/Der",
            "Ctrl+Z",
            "F1/F2/F3",
            "?",
            "Blender",
            "Maya",
            "CAD",
            "Rueda",
            "Ctrl+Rueda",
            // Modo editor 2D (4.1).
            "E ",
            "M / V",
            "Enter",
            "BDer",
            "montana",
            // Navegación 3D (5.8): el arrastre izquierdo GIRA, Shift traslada y
            // el click selecciona. Ya no se busca "P " ni "manita": la
            // herramienta mano se retiró porque paneaba (traslación) cuando lo
            // que se pedía era girar en 3D, y encima detrás de un modo. Lo que
            // la ayuda DEBE explicar ahora es cómo un mismo botón hace las dos
            // cosas sin modo, que es lo único no evidente del esquema nuevo.
            "GIRA",
            "Shift+BIzq",
            "CLICK BIzq",
            "Ctrl+click",
            // Validación en vivo (4.2): el overlay y su límite honesto deben
            // estar explicados en la ayuda.
            "Kawasaki",
            "Maekawa",
            "1-GDL",
        ] {
            assert!(joined.contains(needle), "falta {needle:?} en la ayuda");
        }
    }
}
