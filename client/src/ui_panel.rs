//! Panel de acciones on-screen y overlay de ayuda (Fase 4.4) como datos y
//! funciones PURAS.
//!
//! El pivot de Fase 4 relega la IA y los presets a asistencia opcional: cada
//! acción sigue existiendo pero debe ser descubrible con BOTONES visibles
//! (más su atajo) sin leer código. Este módulo define el catálogo de botones
//! del panel ([`ACTION_CATALOG`]), el contenido estático del overlay de ayuda
//! ([`HELP`], tecla `?`) y el estado puro de visibilidad de ese overlay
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

use bevy_egui::egui;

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
    /// Herramienta CURVA del editor (tecla `O`): pliegues curvos por puntos.
    ToolCurve,
    /// Herramienta FORMAS del editor (tecla `U`): círculos y polígonos desde el centro.
    ToolShape,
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
    /// DISEÑAR el patrón a partir del árbol dibujado (`tree_design`): del muñeco de palos al
    /// patrón, en segundo plano.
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
    /// CANCELAR el cálculo del plegado 3D en curso (botón, o `Escape` mientras calcula). Solo se
    /// ofrece calculando; sin cálculo no hace nada. No toca el documento ni el modelo 3D.
    CancelBuild,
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
    /// Abrir los ajustes de la aplicación (`Ctrl+,`).
    OpenSettings,
    /// Mostrar/ocultar el overlay de ayuda (tecla `?`).
    ToggleHelp,
    /// Contar un fallo: abre la ventana que prepara el issue ([`crate::report`]).
    ReportProblem,
}

impl UiAction {
    /// Todas las variantes, para poder verificar cobertura del panel en tests
    /// (Rust no genera esta lista sola sin derives externos).
    pub const ALL: [UiAction; 26] = [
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
        UiAction::ToolCurve,
        UiAction::ToolShape,
        UiAction::StageTree,
        UiAction::StagePattern,
        UiAction::DesignFromTree,
        UiAction::SimulatePhysics,
        UiAction::FoldPhysics,
        UiAction::CancelBuild,
        UiAction::EditCurrentPattern,
        UiAction::Undo,
        UiAction::Redo,
        UiAction::OpenSettings,
        UiAction::ToggleHelp,
        UiAction::ReportProblem,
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

impl ButtonSpec {
    /// La etiqueta sin su atajo.
    pub fn name(&self) -> &'static str {
        self.label.rsplit_once(" (").map_or(self.label, |(name, _)| name)
    }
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
    /// La barra flotante de cada pestaña y su panel. Las herramientas (Seleccionar/Dibujar/Axiomas)
    /// viven ahí y SOLO ahí: repetirlas en la barra superior era ruido — el
    /// panel ya las muestra con su estado activo, junto a la pluma y las capas.
    EditorPanel,
}

/// Catálogo de acciones (7.3, antes `PANEL_BUTTONS`). El icono de cada una está en
/// `icons::of`. El orden es el de pintado dentro de cada superficie.
pub const ACTION_CATALOG: &[ButtonSpec] = &[
    // Las PESTAÑAS primero, en el orden del trabajo: forma, pliegues, plegado.
    ButtonSpec { label: "Árbol (T)", action: UiAction::StageTree, surface: Surface::Toolbar },
    ButtonSpec {
        label: "Patrón 2D (P)",
        action: UiAction::StagePattern,
        surface: Surface::Toolbar,
    },
    ButtonSpec { label: "Vista 3D (E)", action: UiAction::ToggleEditor, surface: Surface::Toolbar },
    // Historial a continuación, siempre a la vista: deshacer es la red de
    // seguridad del dibujo, y tenerla a la vista invita a experimentar.
    ButtonSpec { label: "Deshacer (Ctrl+Z)", action: UiAction::Undo, surface: Surface::Toolbar },
    ButtonSpec { label: "Rehacer (Ctrl+Y)", action: UiAction::Redo, surface: Surface::Toolbar },
    // Barra compacta: el flujo principal del editor, siempre a la mano.
    ButtonSpec {
        label: "Seleccionar (S)",
        action: UiAction::ToolSelect,
        surface: Surface::EditorPanel,
    },
    ButtonSpec { label: "Dibujar (D)", action: UiAction::ToolDraw, surface: Surface::EditorPanel },
    ButtonSpec { label: "Axiomas (A)", action: UiAction::ToolAxiom, surface: Surface::EditorPanel },
    ButtonSpec { label: "Curva (O)", action: UiAction::ToolCurve, surface: Surface::EditorPanel },
    ButtonSpec { label: "Formas (U)", action: UiAction::ToolShape, surface: Surface::EditorPanel },
    ButtonSpec { label: "Mano (H)", action: UiAction::ToolHand, surface: Surface::EditorPanel },
    ButtonSpec {
        label: "Generar patrón (Shift+T)",
        action: UiAction::DesignFromTree,
        surface: Surface::EditorPanel,
    },
    ButtonSpec {
        label: "Simular en 3D (Enter)",
        action: UiAction::BuildFromSketch,
        surface: Surface::Toolbar,
    },
    ButtonSpec {
        label: "Plegar por física (F6)",
        action: UiAction::FoldPhysics,
        surface: Surface::Toolbar,
    },
    // Solo se pinta mientras se calcula (ver `ui::toolbar_entry`); en el palette siempre está y,
    // sin cálculo, no hace nada.
    ButtonSpec {
        label: "Cancelar el cálculo (Esc)",
        action: UiAction::CancelBuild,
        surface: Surface::Toolbar,
    },
    ButtonSpec {
        label: "Editar este patrón (Ctrl+E)",
        action: UiAction::EditCurrentPattern,
        surface: Surface::EditorPanel,
    },
    ButtonSpec {
        label: "Plegar o pausar (Espacio)",
        action: UiAction::ToggleFoldPlayback,
        surface: Surface::EditorPanel,
    },
    ButtonSpec {
        label: "Reiniciar la física (F5)",
        action: UiAction::SimulatePhysics,
        surface: Surface::EditorPanel,
    },
    ButtonSpec {
        label: "Ajustes (Ctrl+,)",
        action: UiAction::OpenSettings,
        surface: Surface::Toolbar,
    },
    // Menú IA: la generación y los presets ceden espacio de pantalla al papel.
    ButtonSpec { label: "Generar (G)", action: UiAction::Generate, surface: Surface::Ia },
    ButtonSpec {
        label: "Candidato anterior (RePág)",
        action: UiAction::CandidatePrev,
        surface: Surface::Ia,
    },
    ButtonSpec {
        label: "Candidato siguiente (AvPág)",
        action: UiAction::CandidateNext,
        surface: Surface::Ia,
    },
    ButtonSpec { label: "Domo (1)", action: UiAction::LoadDome, surface: Surface::Ia },
    ButtonSpec { label: "Puente (2)", action: UiAction::LoadBridge, surface: Surface::Ia },
    // Menú Ayuda.
    ButtonSpec {
        label: "Atajos de teclado (?)",
        action: UiAction::ToggleHelp,
        surface: Surface::Ayuda,
    },
    ButtonSpec {
        label: "Reportar un problema…",
        action: UiAction::ReportProblem,
        surface: Surface::Ayuda,
    },
];

/// La IA (generar candidatos con el VAE del `ai-service`, ciclarlos y las formas
/// predefinidas) está OCULTA desde el 2026-12-20: su arquitectura se va a
/// redefinir. Con `false` no se ve el menú IA ni sus atajos en la ayuda, sus
/// sistemas no corren y el arranque no valida los candidatos del VAE. El código
/// se conserva: volver a mostrarla es poner `true` aquí.
pub const AI_ENABLED: bool = false;

/// ¿Hay IA en este build? Hace falta que esté habilitada ([`AI_ENABLED`]) y que
/// haya endpoint de inferencia resuelto. Con `false` desaparecen el menú IA, sus
/// entradas del palette y sus filas de la ayuda (spec `inference-availability`).
pub fn ai_available() -> bool {
    AI_ENABLED && crate::app::build_inference_endpoint().is_some()
}

/// ¿Se muestra esta entrada del catálogo? Todo el menú IA depende de la IA.
fn visible_with(spec: &ButtonSpec, ai: bool) -> bool {
    ai || spec.surface != Surface::Ia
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
    let q = plain(query.trim());
    ACTION_CATALOG
        .iter()
        .filter(|spec| visible_with(spec, ai))
        .filter(|spec| q.is_empty() || plain(spec.label).contains(&q))
        .collect()
}

/// En minúsculas y sin acentos: «arbol» encuentra «Árbol».
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            c => c,
        })
        .collect()
}

/// Filas de la ayuda del build actual (sin la sección «Menú IA» si no hay IA).
pub fn help_rows() -> Vec<&'static HelpRow> {
    help_rows_with(ai_available())
}

/// [`help_rows`] con la disponibilidad de IA explícita (pura).
pub fn help_rows_with(ai: bool) -> Vec<&'static HelpRow> {
    HELP.iter().filter(|r| ai || !is_ai_help_row(r)).collect()
}

/// ¿Es la sección «Menú IA» de la ayuda o uno de sus atajos?
fn is_ai_help_row(row: &HelpRow) -> bool {
    row.is_section("Menú IA") || ["G", "RePag/AvPag", "1 / 2"].iter().any(|k| row.is_key(k))
}

/// Una fila de la ayuda: un encabezado de sección o un par tecla/descripción.
/// La descripción se parte en líneas dentro de su columna (ver `help_grid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpRow {
    /// Encabezado de un grupo de atajos.
    Section(&'static str),
    /// Tecla (o gesto) y lo que hace.
    Key(&'static str, &'static str),
}

impl HelpRow {
    /// `true` si es la fila de ESA tecla.
    pub fn is_key(&self, keys: &str) -> bool {
        matches!(self, HelpRow::Key(k, _) if *k == keys)
    }

    /// `true` si es el encabezado de ESA sección.
    pub fn is_section(&self, title: &str) -> bool {
        matches!(self, HelpRow::Section(t) if *t == title)
    }
}

/// Contenido del overlay de ayuda (tecla o botón `?`). Es la cara HUMANA del
/// mapa de atajos; la referencia técnica sigue siendo la tabla del
/// doc-comment de `input_map`. Texto en español con acentos: lo pinta la
/// fuente proporcional de egui, que sí los trae.
pub const HELP: &[HelpRow] = &[
    HelpRow::Section("Editor 2D"),
    HelpRow::Key("E", "Cambia entre la vista 3D y la pestaña de edición en la que estabas"),
    HelpRow::Key("D / S / A", "Herramienta: Dibujar / Seleccionar / Axiomas"),
    HelpRow::Key(
        "O",
        "Herramienta CURVA: un clic por punto; doble clic o Intro la termina, y luego se retoca arrastrando",
    ),
    HelpRow::Key(
        "U",
        "Herramienta FORMAS: cuadrado, círculo o polígono arrastrando desde el centro. Con la pluma de corte, recorta la hoja",
    ),
    HelpRow::Key("T", "Pestaña ÁRBOL: para diseñar la FORMA con un muñeco de palos. Una punta = una solapa."),
    HelpRow::Key("P", "Pestaña PATRÓN 2D: los pliegues sobre el papel"),
    HelpRow::Key("H", "Herramienta MANO: el botón izquierdo mueve el papel desde cualquier sitio"),
    HelpRow::Key(
        "Espacio+BIzq",
        "Mano TEMPORAL mientras Espacio esté pulsado; también BCen. Ninguna herramienta dibuja.",
    ),
    HelpRow::Key("F", "Reencuadra el papel (y lo endereza)"),
    HelpRow::Key(
        "R / Shift+R",
        "Gira la VISTA 15 grados en un sentido o en el otro («Papel y vista», en la barra, la endereza)",
    ),
    HelpRow::Key(
        "Bordes",
        "Arrastra desde la banda de regla para crear una GUÍA (soltarla fuera del papel la elimina)",
    ),
    HelpRow::Key("Ctrl+,", "Ajustes: tema, tamaño, proyectos y agentes"),
    HelpRow::Key("Ctrl+K", "Paleta de comandos (todas las acciones, filtrables)"),
    HelpRow::Key("Ctrl+Z / Y", "Deshacer / rehacer el dibujo"),
    HelpRow::Key("Rueda", "Zoom al cursor"),
    HelpRow::Section("Dibujar"),
    HelpRow::Key(
        "Arrastrar",
        concat!(
            "BIzq dibuja un trazo (con imán a la rejilla de familias H/V y diagonales de 45°, ",
            "extremos, cruces, medios, guías y ángulos de 22,5°)"
        ),
    ),
    HelpRow::Key("Ctrl", "Al dibujar: se pega a CUALQUIER punto de la línea más cercana (como ORIPA)"),
    HelpRow::Key("BDer", "Borra el trazo cercano al cursor"),
    HelpRow::Key(
        "M / V / X",
        "Pluma montaña / valle / corte. Elegir pluma ACTIVA la herramienta Dibujar.",
    ),
    HelpRow::Key("C", "Cambia montaña/valle del trazo cercano"),
    HelpRow::Key(
        "Papel redondo",
        concat!(
            "En «Papel y vista», forma Redondo: trae una rejilla radial. «Simetría radial» repite ",
            "alrededor del centro lo que dibujas, borras o cambias con C."
        ),
    ),
    HelpRow::Key(
        "Corte",
        concat!(
            "Son TIJERAS: recorta el papel de BORDE A BORDE y se queda el trozo mayor, así un ",
            "cuadrado llega a ser rombo u octógono. Un trazo que NO cruza el papel se rechaza ",
            "con aviso. Ctrl+Z deshace el recorte; «Empezar de cero» deja la hoja cuadrada en ",
            "blanco."
        ),
    ),
    HelpRow::Section("Seleccionar"),
    HelpRow::Key("Click", "Selecciona (Ctrl añade o quita; en vacío deselecciona)"),
    HelpRow::Key(
        "Arrastrar",
        "Desde un extremo lo mueve; desde el trazo mueve la selección; desde vacío, rectángulo",
    ),
    HelpRow::Key("BDer", "Menú contextual (copiar, pegar, agrupar...)"),
    HelpRow::Key("Supr", "Borra la selección"),
    HelpRow::Key("Ctrl+C/V/D", "Copiar / pegar / duplicar la selección"),
    HelpRow::Key(
        "Restricciones",
        concat!(
            "Con 1-2 elementos: añade restricciones (paralela, perpendicular, ángulo, ",
            "longitud, coincidencia, simetría). «Resolver» ajusta la geometría. ",
            "Verde = OK, amarillo = redundante, rojo = violada."
        ),
    ),
    HelpRow::Key(
        "Axiomas",
        concat!(
            "Elige O1..O7, Incentro o por Valor en el panel; cada clic aporta un punto o una ",
            "recta. Salida: Referencia o pliegue Montaña/Valle. Esc deshace."
        ),
    ),
    HelpRow::Section("Fase árbol"),
    HelpRow::Key(
        "D · arrastrar",
        "Traza una línea desde donde pulses: un nodo, un hueso o en vacío. Alt: sin ajuste",
    ),
    HelpRow::Key(
        "D · clic",
        "Un clic pone el principio y otro el final. Dos en el mismo sitio de un hueso: articulación",
    ),
    HelpRow::Key("S · arrastrar", "Mueve un nodo o una rama. En vacío: rectángulo de selección"),
    HelpRow::Key("Doble clic", "Elige la rama entera. Con Shift y clic se eligen varios nodos"),
    HelpRow::Key("Ctrl+D en el árbol", "Duplica la rama elegida en el primer hueco libre"),
    HelpRow::Key("M / Shift+M", "Refleja la rama a los lados / arriba y abajo"),
    HelpRow::Key("Ctrl+C / Ctrl+V", "Copia una rama y la pega en otro nodo"),
    HelpRow::Key("Supr en el árbol", "Borra lo elegido sin dejar trozos sueltos"),
    HelpRow::Key("Botón derecho", "Todas las operaciones de la rama: repetir en círculo, dividir..."),
    HelpRow::Key(
        "Shift+T",
        concat!(
            "GENERAR el patrón: empaqueta las puntas y rellena con la molécula universal. ",
            "La escala hallada es COTA INFERIOR: el empaquetado óptimo es NP-duro."
        ),
    ),
    HelpRow::Section("Plegar en 3D"),
    HelpRow::Key(
        "Enter",
        concat!(
            "Pasa el patrón a 3D: rígido certificado si pliega con 1 grado de libertad y, si ",
            "no, por FÍSICA. Entra SIN plegar: la rueda pliega a mano y Espacio anima."
        ),
    ),
    HelpRow::Key(
        "F6",
        "Plegar por FÍSICA: aproximado, pero pliega patrones sin trayectoria rígida",
    ),
    HelpRow::Key(
        "F5",
        "Simular física del papel (relajación elástica con colisión continua)",
    ),
    HelpRow::Key("Tab", "Vista 3D / patrón 2D"),
    HelpRow::Key(
        "Ctrl+E",
        "Traer el patrón que se ve en 3D al EDITOR (presets, candidatos de la IA e importados)",
    ),
    HelpRow::Key("Espacio", "Play/pausa de la animación de plegado (rígida o física)"),
    HelpRow::Key("Rueda", "Plegar / desplegar a mano"),
    HelpRow::Key("Izq/Der", "Retroceder / avanzar un fotograma"),
    HelpRow::Key("ARRASTRA BIzq", "GIRA el modelo 3D hacia cualquier lado. Sin modos ni teclas."),
    HelpRow::Key("BDer (3D)", "MUEVE el papel, con cualquier herramienta. También Shift+BIzq"),
    HelpRow::Key("H en 3D", "Cambia entre girar y la MANO: el botón izquierdo mueve el papel"),
    HelpRow::Key("CLICK BIzq", "Selecciona (pulsar y soltar SIN arrastrar)"),
    HelpRow::Key("Ctrl+click", "Añadir o quitar de la selección"),
    HelpRow::Section("Archivo"),
    HelpRow::Key(
        "Menú Archivo",
        concat!(
            "Nuevo, Abrir y Guardar proyecto (.origami). Importar patrón (FOLD, .cp de ORIPA, ",
            "SVG, PDF o PNG de rejilla). Exportar el patrón a FOLD, PDF, PNG o SVG."
        ),
    ),
    HelpRow::Key(
        "Perfiles",
        concat!(
            "«Color» es la leyenda de ORIPA (montaña roja, valle azul, borde y corte negros); ",
            "«Impresión» va todo en negro con el valle discontinuo, lo único que sobrevive a una ",
            "láser en blanco y negro."
        ),
    ),
    HelpRow::Key(
        "PDF",
        concat!(
            "Lleva leyenda y la ESCALA impresa en mm: imprime al 100 % (sin ajuste de página) ",
            "y el tamaño se respeta."
        ),
    ),
    HelpRow::Key(
        "Navegador",
        "Exportar DESCARGA y abrir/importar es PEGAR el JSON. Autoguardado cada 20 s.",
    ),
    HelpRow::Section("Validación en vivo"),
    HelpRow::Key("Verde", "Pliega plano en local (Kawasaki + Maekawa + Big-Little-Big y crimp)"),
    HelpRow::Key("Rojo", "Viola Kawasaki: ningún montaña/valle lo salva"),
    HelpRow::Key("Ámbar", "Pasa Kawasaki, pero esa asignación montaña/valle no pliega plano"),
    HelpRow::Key("Borde ámbar", "Al trazado le falta cerrar (colgante)"),
    HelpRow::Key(
        "OJO",
        concat!(
            "El verde es LOCAL, vértice a vértice. Que todos plieguen plano NO implica que el ",
            "patrón lo haga (eso es NP-duro), ni que exista plegado rígido de un grado de libertad (solo las ",
            "tiras lo certifican). Enter da el veredicto completo."
        ),
    ),
    HelpRow::Section("Menú IA"),
    HelpRow::Key("G", "Generar candidatos (IA, ai-service)"),
    HelpRow::Key("RePag/AvPag", "Candidato anterior / siguiente"),
    HelpRow::Key("1 / 2", "Forma predefinida: domo / puente"),
    HelpRow::Section("General"),
    HelpRow::Key("F", "Encuadra lo elegido; sin nada elegido, el papel entero y la vista derecha"),
    HelpRow::Key("F1/F2/F3", "Preset de input: Blender / Maya / CAD"),
    HelpRow::Key("?", "Mostrar u ocultar esta ayuda"),
    HelpRow::Key(
        "Cámara",
        concat!(
            "Blender: orbita BCen (o Alt+BIzq), panea Shift+BCen. Maya: orbita Alt+BIzq, ",
            "panea Alt/Shift+BCen, zoom Alt+BDer. CAD: orbita Shift+BCen, panea BCen."
        ),
    ),
    HelpRow::Key("Ctrl+Rueda", "Zoom al cursor (todos los presets)"),
];

/// Pinta la ayuda como cuadrícula tecla/descripción. La descripción se parte
/// en líneas dentro de su columna, de modo que la continuación no cae bajo las
/// teclas. Devuelve la respuesta de la cuadrícula (su `rect` es lo ocupado).
pub fn help_grid(ui: &mut egui::Ui, rows: &[HelpRow]) -> egui::Response {
    egui::Grid::new("help_grid")
        .num_columns(2)
        .spacing([12.0, 4.0])
        .striped(true)
        .show(ui, |ui| {
            for row in rows {
                match row {
                    HelpRow::Section(title) => {
                        ui.heading(*title);
                        ui.label("");
                    }
                    HelpRow::Key(keys, desc) => {
                        ui.label(egui::RichText::new(*keys).monospace().strong());
                        ui.add(egui::Label::new(*desc).wrap());
                    }
                }
                ui.end_row();
            }
        })
        .response
}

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

    /// Toda la ayuda como texto plano: «tecla descripción» por fila.
    fn help_text() -> String {
        HELP.iter()
            .map(|r| match r {
                HelpRow::Section(t) => (*t).to_string(),
                HelpRow::Key(k, d) => format!("{k} {d}"),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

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
    /// descubrible desde el propio botón) y que su nombre se queda sin él.
    #[test]
    fn labels_announce_their_shortcut() {
        // Contar un fallo no lleva atajo: se usa de vez en cuando y no merece una tecla.
        let keyless = |s: &&ButtonSpec| s.action != UiAction::ReportProblem;
        for spec in ACTION_CATALOG.iter().filter(keyless) {
            assert!(
                spec.label.contains('(') && spec.label.ends_with(')'),
                "la etiqueta {:?} debe anunciar su atajo entre paréntesis",
                spec.label
            );
            assert!(!spec.name().contains('('), "{:?}", spec.name());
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
        assert_eq!(palette_matches_with("", true).len(), ACTION_CATALOG.len());
        let sim = palette_matches("SIMULAR");
        assert_eq!(sim.len(), 1);
        assert_eq!(sim[0].action, UiAction::BuildFromSketch);
        assert_eq!(palette_matches("arbol")[0].action, UiAction::StageTree, "sin acento también");
        assert!(palette_matches("xyzzy").is_empty());
        let candidato = palette_matches_with("candidato", true);
        assert_eq!(candidato.len(), 2, "anterior y siguiente");
    }

    /// GARANTIZA: sin IA desaparece el menú IA entero (generar, candidatos y
    /// formas predefinidas) de la barra y del palette; con IA sigue entero.
    #[test]
    fn sin_ia_el_catalogo_no_ofrece_nada_del_menu_ia() {
        let con_ia: Vec<_> = actions_in_with(Surface::Ia, true).map(|s| s.action).collect();
        assert!(con_ia.contains(&UiAction::Generate));
        assert_eq!(con_ia.len(), 5);
        assert_eq!(actions_in_with(Surface::Ia, false).count(), 0, "el menú IA desaparece");
        for query in ["generar", "candidato", "domo", "puente"] {
            let de_ia =
                |ai| palette_matches_with(query, ai).iter().any(|s| s.surface == Surface::Ia);
            assert!(de_ia(true), "{query}");
            assert!(!de_ia(false), "{query}");
        }
        assert_eq!(palette_matches_with("", false).len(), ACTION_CATALOG.len() - 5);
    }

    /// GARANTIZA: la IA está oculta en este build mientras se redefine su
    /// arquitectura; volver a mostrarla es cambiar `AI_ENABLED`, a propósito.
    #[test]
    fn la_ia_esta_oculta_en_este_build() {
        assert!(!ai_available());
        assert_eq!(actions_in(Surface::Ia).count(), 0);
        assert!(help_rows().iter().all(|r| !r.is_section("Menú IA")));
    }

    /// GARANTIZA (4.3): la fila `G` de la ayuda solo existe con IA.
    #[test]
    fn sin_ia_la_ayuda_no_menciona_la_tecla_g() {
        let fila_g = |ai| help_rows_with(ai).iter().any(|r| r.is_key("G"));
        assert!(fila_g(true));
        assert!(!fila_g(false), "sin IA no se anuncia un atajo que no hace nada");
        assert_eq!(help_rows_with(true).len(), HELP.len());
        let sin_ia = help_rows_with(false);
        assert_eq!(sin_ia.len(), HELP.len() - 4, "la sección «Menú IA» y sus tres atajos");
        for keys in ["RePag/AvPag", "1 / 2"] {
            assert!(sin_ia.iter().all(|r| !r.is_key(keys)), "{keys}");
        }
    }

    /// GARANTIZA (#4): ninguna descripción se repite (Shift+T salía dos veces).
    #[test]
    fn help_has_no_duplicated_descriptions() {
        let mut vistas = std::collections::HashSet::new();
        for fila in HELP {
            if let HelpRow::Key(_, desc) = fila {
                assert!(vistas.insert(*desc), "descripción repetida: {desc:?}");
            }
        }
        let shift_t = HELP.iter().filter(|r| r.is_key("Shift+T")).count();
        assert_eq!(shift_t, 1, "Shift+T una sola vez");
    }

    /// GARANTIZA (#4): la sección de archivo cita la importación de PDF.
    #[test]
    fn help_mentions_pdf_import() {
        let importar = HELP.iter().any(|r| match r {
            HelpRow::Key(_, d) => d.contains("Importar") && d.contains("PDF"),
            _ => false,
        });
        assert!(importar, "la ayuda debe decir que se importa PDF");
    }

    /// GARANTIZA (#4): sin los sustitutos ASCII de antes («disenar», «muneco»,
    /// «patron »...): la ayuda lleva acentos y ñ.
    #[test]
    fn help_text_is_accented_not_ascii_stand_ins() {
        let todo = help_text();
        for malo in ["disenar", "muneco", "patron ", "montana", "anade", "tamano", "ARBOL"] {
            assert!(!todo.contains(malo), "queda un sustituto ASCII: {malo:?}");
        }
        for bueno in ["diseñar", "muñeco", "patrón", "montaña"] {
            assert!(todo.contains(bueno), "falta {bueno:?} con su acento");
        }
    }

    /// GARANTIZA (#4): una descripción larga se parte DENTRO de la columna de
    /// descripción: la cuadrícula no pasa del ancho disponible.
    #[test]
    fn help_grid_wraps_long_descriptions_inside_the_width() {
        let largo =
            "una descripción muy larga que no cabe en una sola línea a 520 píxeles y debe partirse";
        let rows = [HelpRow::Key("Ctrl+K", largo), HelpRow::Key("F", "corta")];
        let ctx = egui::Context::default();
        let mut ancho = f32::MAX;
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::SidePanel::left("h").exact_width(520.0).show(ctx, |ui| {
                    ancho = help_grid(ui, &rows).rect.width();
                });
            });
        }
        assert!(ancho <= 520.0, "la cuadrícula mide {ancho}");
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
        let joined = help_text();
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
            "montaña",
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
            "grado de libertad",
        ] {
            assert!(joined.contains(needle), "falta {needle:?} en la ayuda");
        }
    }
}
