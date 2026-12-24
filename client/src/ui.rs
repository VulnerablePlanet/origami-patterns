//! Adaptador egui del workspace (Fase 6.0 → 7.3): barra COMPACTA superior
//! (menús Archivo/Insertar/IA/Ayuda + controles esenciales del flujo), barra
//! de estado y ventana de ayuda. El panel derecho de acciones se retiró en 7.3
//! para maximizar el área de papel; su contenido vive en la barra y los menús.
//!
//! Misma regla que `app`: aquí NO vive lógica. El catálogo de botones, el
//! texto de la ayuda y el estado de visibilidad son de `ui_panel` (puro); el
//! system [`workspace_ui`] solo los PINTA con egui y traduce cada pulsación a
//! un mensaje [`UiActionMsg`] que consumen LOS MISMOS systems de teclado de
//! `app` — un botón jamás reimplementa una acción (contrato de 4.4, intacto).
//!
//! Diferencias operativas respecto al panel `bevy_ui` de la Fase 4.4:
//! - Los systems de egui corren en el schedule `EguiPrimaryContextPass` de
//!   bevy_egui (modo multipass), no en `Update`. Un [`UiActionMsg`] emitido
//!   por botón puede consumirse en el `Update` del frame siguiente (los
//!   mensajes de Bevy viven dos frames): a 60 fps son ≤16 ms, imperceptible
//!   para un click de ratón. El teclado sigue siendo mismo-frame.
//! - "¿El puntero está sobre la UI?" ya no se responde consultando nodos
//!   `bevy_ui` ([`pointer_over_ui`] desapareció): egui lo sabe de primera
//!   mano y [`workspace_ui`] lo publica en [`UiHoverRes`] al cerrar el frame
//!   de UI. Los systems de picking/gestos leen ese recurso (el valor es del
//!   último frame pintado — un frame de latencia en el borde de un panel,
//!   mismo orden de imprecisión que tenía `Interaction`).

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::app::{InferenceState, InferenceStateRes};
use crate::editor::BuildFeedback;
use crate::editor_ui::{EditorCursorRes, EditorFeedbackRes, EditorModeRes, EditorPenRes};
use crate::icons;
use crate::physics_pacing::{physics_progress, refining_note, PhysicsProgress};
use crate::settings::{Section, SettingsRes};
use crate::theme;
use crate::track_stages::{
    approx_spans, milestone_marks, next_milestone, penetration_spans, stage_at, tick_under_pointer,
    tick_x, ApproxSpan, PenSpan, StageMark,
};
use crate::ui_panel::{self, HelpOverlay, Surface, UiAction};
use editor_core::stage::DesignStage;
use engine::planar::SegmentAssignment;

/// Mensaje "se pulsó un botón/ítem de menú que pide esta acción". Uno por
/// click. Los consumidores son los systems de `app` de cada acción (que
/// funden tecla O botón sobre el mismo predicado de `input_map`) y
/// [`toggle_help`].
#[derive(Message)]
pub struct UiActionMsg(pub UiAction);

/// Estado del overlay de ayuda (puro en `ui_panel`, wrapper para el ECS).
#[derive(Resource, Default)]
pub struct HelpOverlayRes(pub HelpOverlay);

/// `true` si el puntero está sobre la UI de egui (panel, menú, ventana) según
/// el último frame de UI pintado. Sustituye a `pointer_over_ui`: los systems
/// de gestos/picking de `app` y `editor_ui` lo leen para NO interpretar
/// contra la escena un click destinado a la UI.
#[derive(Resource, Default)]
pub struct UiHoverRes(pub bool);

/// ¿Hay una ventana modal abierta? El teclado es suyo (ver `input_gate`).
#[derive(Resource, Default)]
pub struct ModalOpenRes(pub bool);

/// Área del viewport que NO tapan los paneles de egui, publicada por el pass de
/// egui igual que [`UiHoverRes`]. La cámara del editor la usa para encuadrar el
/// papel contra lo que el usuario VE (si se encuadra contra la ventana entera,
/// el panel lateral se come el papel y lo deja descentrado).
#[derive(Resource, Default)]
pub struct UiFreeAreaRes(pub crate::view_transition::FreeArea);

/// Command palette (Ctrl+K, 6.4): estado de la ventana de comandos. Es otra
/// cara del MISMO catálogo (`ui_panel::palette_matches`): cada entrada emite
/// el mismo `UiActionMsg` que su botón/tecla.
#[derive(Resource, Default)]
pub struct CommandPaletteRes {
    pub open: bool,
    pub query: String,
}

/// Ctrl+K alterna el palette (abre limpio). Sin gates: los comandos deben
/// poder invocarse desde cualquier vista.
pub fn command_palette_toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut palette: ResMut<CommandPaletteRes>,
) {
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if ctrl && keys.just_pressed(KeyCode::KeyK) {
        palette.open = !palette.open;
        palette.query.clear();
    }
}

/// Lo que la BARRA DE PLEGADO lee y escribe: el modelo rígido, la física y la pista. Va empaquetado
/// para que `workspace_ui` no pase de los 16 parámetros que admite un sistema de Bevy.
#[derive(bevy::ecs::system::SystemParam)]
pub struct FoldBarParams<'w> {
    model: ResMut<'w, crate::app::FoldModelRes>,
    physics: ResMut<'w, crate::app::PhysicsSessionRes>,
    figure: ResMut<'w, crate::final_figure::FinalFigureRes>,
    anim: ResMut<'w, crate::app::FoldAnimationRes>,
}

/// Si el servidor de agentes está en marcha (solo escritorio): el recurso existe si está
/// instalado, y sin él la barra no ofrece el botón. Vive aquí, y no en `agents`, porque la barra
/// también compila a la web.
#[derive(Resource, Default)]
pub struct AgentsStatusRes {
    pub running: bool,
}

/// El panel del chat (solo escritorio), con la misma razón para vivir aquí.
#[derive(Resource, Default)]
pub struct ChatStatusRes {
    pub open: bool,
    /// Hay una respuesta en marcha.
    pub busy: bool,
}

/// Pinta el workspace completo (menú, panel de acciones, barra de estado,
/// ayuda) y publica [`UiHoverRes`]. Corre en `EguiPrimaryContextPass`.
#[allow(clippy::too_many_arguments)]
pub fn workspace_ui(
    mut contexts: EguiContexts,
    inference: Res<InferenceStateRes>,
    editor_feedback: Res<EditorFeedbackRes>,
    // En una tupla porque Bevy admite 16 parámetros.
    (editor_mode, stage): (Res<EditorModeRes>, Res<crate::editor_ui::EditorStageRes>),
    pen: Res<EditorPenRes>,
    cursor: Res<EditorCursorRes>,
    file_status: Res<crate::file_io::FileStatusRes>,
    mut overlay: ResMut<HelpOverlayRes>,
    mut palette: ResMut<CommandPaletteRes>,
    mut bar: FoldBarParams,
    mut diagnosis: ResMut<crate::fold_diagnosis::FoldDiagnosisRes>,
    mut file_action: ResMut<crate::file_io::FileActionRes>,
    mut generator: ResMut<crate::generators_ui::EditorGeneratorRes>,
    mut project: crate::project_session::ProjectHeaderParams,
    (agents, mut chat, mut settings): (
        Option<Res<AgentsStatusRes>>,
        Option<ResMut<ChatStatusRes>>,
        ResMut<SettingsRes>,
    ),
    mut writer: MessageWriter<UiActionMsg>,
) -> Result {
    let ctx = contexts.ctx_mut()?;

    // «Cancelar» se ofrece mientras haya ALGO que cancelar: la construcción o, en 3D, lo que el 3D
    // calcula (ver `build_task::CancelTarget`), con la misma regla que `editor_cancel_build`.
    let cancellable = crate::build_task::cancel_target(crate::build_task::work_in_flight(
        editor_feedback.0 == BuildFeedback::Computing,
        editor_mode.0,
        &bar.physics,
        &bar.figure,
    ))
    .is_some();
    // Barra compacta superior (7.3): menús (Archivo/Insertar/IA/Ayuda) + los
    // controles esenciales del flujo. El panel derecho de acciones se retiró
    // para maximizar el papel; su contenido vive ahora en la barra y los menús.
    top_bar(
        ctx,
        &inference,
        stage.0.current(),
        &editor_feedback,
        cancellable,
        &mut file_action,
        &mut generator,
        &mut project,
        agents.map(|a| a.running),
        chat.as_deref_mut(),
        &mut settings,
        &mut writer,
    );
    fold_bar(ctx, &editor_mode, &mut bar, &mut diagnosis, &mut writer);
    if status_bar(ctx, &inference, &editor_feedback, stage.0.current(), &pen, &cursor, &file_status)
    {
        writer.write(UiActionMsg(UiAction::CancelBuild));
    }
    help_window(ctx, &mut overlay.0);
    palette_window(ctx, &mut palette, &mut writer);
    crate::generators_ui::generator_dialog(ctx, &mut generator);
    Ok(())
}

/// BARRA DE PLEGADO: control estático en la parte inferior, encima del papel.
///
/// Va en egui —y no con gizmos en el mundo— justamente por lo que se pedía: un
/// control de la INTERFAZ no debe viajar con el modelo. El slider anterior se
/// dibujaba en coordenadas de mundo y giraba y se alejaba con el papel, que es
/// lo contrario de lo que uno espera de un mando.
///
/// Sirve a los DOS motores con el mismo gesto: si hay sesión de física, conduce
/// su `fold_progress`; si no, la posición fraccional sobre la trayectoria
/// rígida. Un solo mando, la misma semántica: 0 = plano, 1 = plegado.
fn fold_bar(
    ctx: &egui::Context,
    editor_mode: &EditorModeRes,
    bar: &mut FoldBarParams,
    diagnosis: &mut crate::fold_diagnosis::FoldDiagnosisRes,
    writer: &mut MessageWriter<UiActionMsg>,
) {
    if editor_mode.0 {
        return; // en el editor 2D no hay nada que plegar
    }
    // Con la PISTA al mando la barra es la de la pista; si no, la del motor de siempre.
    let drives = bar.figure.drives;
    let (mut fraction, physics_active) = if drives {
        (bar.figure.bar, false)
    } else {
        match bar.physics.0.as_ref() {
            Some(view) => (view.session.fold_progress, true),
            None => (bar.model.0.fraction(), false),
        }
    };
    // Las ETAPAS de la pista (hitos planos certificados): marcas sobre la barra. Una pista de una
    // sola etapa no las tiene.
    let marks = if drives {
        bar.figure.playable_track().map(|(t, _)| milestone_marks(t)).unwrap_or_default()
    } else {
        Vec::new()
    };
    // Los tramos APROXIMADOS (el movimiento real no pudo calcularse): una franja ámbar bajo la
    // barra, distinta de las marcas de hito.
    let spans = if drives {
        bar.figure.playable_track().map(|(t, _)| approx_spans(t)).unwrap_or_default()
    } else {
        Vec::new()
    };
    // Las etapas físicas en las que el papel se cruza: una franja gris, más fina y más abajo que
    // la ámbar (las aproximadas ya llevan la suya). Sin rojo.
    let crossings = if drives {
        bar.figure.playable_track().map(|(t, _)| penetration_spans(t)).unwrap_or_default()
    } else {
        Vec::new()
    };
    let partial = drives && bar.figure.is_partial();
    let mut jump_to = None;
    egui::TopBottomPanel::bottom("fold_bar").show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Plegado");
            if !marks.is_empty() {
                if ui.small_button("‹ etapa").on_hover_text("lleva la barra a la etapa anterior").clicked()
                {
                    jump_to = next_milestone(&marks, fraction, false);
                }
                // El carril más largo deja sitio a las marcas.
                ui.spacing_mut().slider_width = 320.0;
            }
            let slider = ui.add(
                egui::Slider::new(&mut fraction, 0.0..=1.0)
                    .show_value(false)
                    .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
            );
            if !spans.is_empty() {
                draw_approx_spans(ui, &slider, &spans);
            }
            if !crossings.is_empty() {
                draw_crossing_spans(ui, &slider, &crossings);
            }
            if !marks.is_empty() {
                draw_stage_ticks(ui, &slider, &marks);
                if ui.small_button("etapa ›").on_hover_text("lleva la barra a la etapa siguiente").clicked()
                {
                    jump_to = next_milestone(&marks, fraction, true);
                }
            }
            ui.monospace(format!("{:>3.0}%", fraction * 100.0));
            if let Some(mark) = stage_at(&marks, fraction).and_then(|m| m.label()) {
                ui.weak(mark);
            }
            ui.weak(if partial {
                "(tramo parcial: una etapa no se pudo animar)"
            } else if drives {
                "(plegado completo)"
            } else if physics_active {
                "(física)"
            } else {
                "(rígido)"
            });
            // Lo que la física calcula por DETRÁS. Con un patrón grande el
            // recorrido tarda segundos en completarse y, sin esto, la vista
            // parecía colgada. Ver `physics_pacing`.
            let progreso = if drives {
                None
            } else {
                bar.physics.0.as_ref().and_then(|v| physics_progress(&v.session))
            };
            match progreso {
                Some(PhysicsProgress::Building(hecho)) => {
                    ui.separator();
                    ui.spinner();
                    ui.add(
                        egui::ProgressBar::new(hecho as f32)
                            .desired_width(160.0)
                            .text(format!("Plegando por física… {:.0}%", hecho * 100.0)),
                    );
                }
                Some(PhysicsProgress::Refining { fraction, status }) => {
                    // El tiempo transcurrido sale del reloj de egui (vale en
                    // nativo y en web) con el instante de arranque guardado en
                    // su memoria temporal.
                    let ahora = ctx.input(|i| i.time);
                    let id = egui::Id::new("refine_started_at");
                    let inicio = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || ahora));
                    let nota = refining_note(
                        fraction,
                        &status,
                        std::time::Duration::from_secs_f64((ahora - inicio).max(0.0)),
                    );
                    ui.separator();
                    ui.spinner();
                    ui.add(
                        egui::ProgressBar::new(nota.fraction)
                            .desired_width(260.0)
                            .text(nota.bar_text),
                    );
                    ui.weak(nota.detail);
                    // Avisa al motor gráfico: sin entrada del usuario la barra no
                    // se repintaría y el tiempo transcurrido se quedaría congelado.
                    ctx.request_repaint_after(std::time::Duration::from_millis(500));
                }
                None => {
                    ctx.data_mut(|d| d.remove::<f64>(egui::Id::new("refine_started_at")));
                }
            }
            if let Some(target) = jump_to {
                // «Etapa anterior/siguiente»: como arrastrar la barra, pero a un hito.
                bar.anim.0.pause();
                bar.anim.0.seek(target);
                bar.figure.bar = target.clamp(0.0, 1.0);
            } else if slider.changed() {
                if drives {
                    // La barra manda sobre la reproducción: arrastrarla la pausa.
                    bar.anim.0.pause();
                    bar.figure.bar = fraction.clamp(0.0, 1.0);
                } else {
                    match bar.physics.0.as_mut() {
                        Some(view) => view.session.set_fold_progress(fraction),
                        None => bar.model.0.set_fraction(fraction),
                    }
                }
            }
        });
        // DIAGNÓSTICO DE PLEGADO (2a + 2c): solo con física, que es donde un
        // pliegue puede no hacer lo que se le pide (el camino rígido llega por
        // construcción). Ver `crate::fold_diagnosis`.
        if physics_active {
            ui.horizontal(|ui| {
                ui.checkbox(&mut diagnosis.enabled, "Diagnóstico de pliegues").on_hover_text(
                    "pinta cada pliegue segun lo que hace frente a lo que pide el mando: verde alcanza, ambar se queda corto, morado se dobla al reves",
                );
                if diagnosis.enabled {
                    if let Some(ds) = crate::fold_diagnosis::current_diagnoses(&bar.physics) {
                        let r = engine::diagnostics::DiagnosisSummary::of(&ds);
                        let p = theme::of(ui.ctx());
                        ui.colored_label(
                            p.ok,
                            format!("{} alcanzan", r.reached),
                        );
                        ui.colored_label(
                            p.warning,
                            format!("{} cortos", r.short),
                        );
                        ui.colored_label(
                            p.cut,
                            format!("{} al revés", r.reversed),
                        );
                    }
                    ui.weak("· pulsa un pliegue para ver su detalle");
                }
                if let Some(f) = diagnosis.focus {
                    ui.separator();
                    ui.label(format!(
                        "Pliegue seleccionado: {}",
                        crate::fold_diagnosis::status_text(&f.diagnosis)
                    ));
                    if ui
                        .button("Ver en el patrón (E)")
                        .on_hover_text("abre el editor centrado en el trazo de este pliegue")
                        .clicked()
                    {
                        diagnosis.center_on_enter = true;
                        writer.write(UiActionMsg(UiAction::ToggleEditor));
                    }
                    if ui
                        .small_button(crate::editor_panels::CLOSE_ICON)
                        .on_hover_text("quitar la selección")
                        .clicked()
                    {
                        diagnosis.focus = None;
                    }
                }
            });
        }
    });
}

/// Pinta una franja ámbar bajo el carril de la barra en cada tramo que se muestra de forma
/// aproximada. Solo dibuja.
fn draw_approx_spans(ui: &egui::Ui, slider: &egui::Response, spans: &[ApproxSpan]) {
    let amber = theme::of(ui.ctx()).warning;
    for span in spans {
        draw_strip(ui, slider, (span.from, span.to), 8.0, amber);
    }
}

/// Pinta una franja gris fina, bajo la ámbar, en cada etapa física en la que el papel se cruza
/// consigo mismo durante el movimiento (`penetration_spans` ya deja fuera las aproximadas, que
/// llevan la ámbar). Solo dibuja.
fn draw_crossing_spans(ui: &egui::Ui, slider: &egui::Response, spans: &[PenSpan]) {
    let gray = ui.visuals().weak_text_color();
    for span in spans {
        draw_strip(ui, slider, (span.from, span.to), 12.0, gray);
    }
}

/// Una franja de 3 px bajo el carril, de `from` a `to` (posiciones `u`), `drop` px bajo su centro.
fn draw_strip(
    ui: &egui::Ui,
    slider: &egui::Response,
    (from, to): (f64, f64),
    drop: f32,
    color: egui::Color32,
) {
    let rect = slider.rect;
    let (x0, x1) = (
        tick_x(rect.left(), rect.right(), rect.height(), from),
        tick_x(rect.left(), rect.right(), rect.height(), to),
    );
    let y = rect.center().y + drop;
    ui.painter().rect_filled(
        egui::Rect::from_min_max(egui::pos2(x0, y), egui::pos2(x1.max(x0 + 2.0), y + 3.0)),
        1.0,
        color,
    );
}

/// Pinta una marca vertical sobre el deslizador de la barra en cada hito interior de la pista y,
/// al pasar el puntero junto a una, dice de qué etapa es («Etapa 3 de 9: pliegue invertido»).
/// Solo dibuja y lee el puntero: no cambia la barra.
fn draw_stage_ticks(ui: &egui::Ui, slider: &egui::Response, marks: &[StageMark]) {
    let rect = slider.rect;
    let rail = (rect.left(), rect.right(), rect.height());
    let color = ui.visuals().weak_text_color();
    for mark in marks.iter().filter(|m| m.is_interior()) {
        let x = tick_x(rail.0, rail.1, rail.2, mark.u);
        let (top, bottom) = (rect.center().y - 6.0, rect.center().y + 6.0);
        ui.painter().line_segment(
            [egui::pos2(x, top), egui::pos2(x, bottom)],
            egui::Stroke::new(1.5_f32, color),
        );
    }
    if let Some(pointer) = slider.hover_pos() {
        if let Some(label) =
            tick_under_pointer(marks, rail, pointer.x, 6.0).and_then(StageMark::label)
        {
            slider.clone().on_hover_text(label);
        }
    }
}

/// Ventana del command palette (Ctrl+K): buscador + catálogo filtrado.
/// `Enter` ejecuta la primera coincidencia; `Esc` cierra.
fn palette_window(
    ctx: &egui::Context,
    palette: &mut CommandPaletteRes,
    writer: &mut MessageWriter<UiActionMsg>,
) {
    if !palette.open {
        return;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        palette.open = false;
        return;
    }
    let mut close = false;
    egui::Window::new("Comandos")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 60.0))
        .show(ctx, |ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut palette.query)
                    .hint_text("escribe un comando…")
                    .desired_width(280.0),
            );
            response.request_focus();
            let matches = ui_panel::palette_matches(&palette.query);
            let run_first = ctx.input(|i| i.key_pressed(egui::Key::Enter));
            for (i, spec) in matches.iter().enumerate() {
                let hit = ui.selectable_label(false, spec.label).clicked() || (run_first && i == 0);
                if hit {
                    writer.write(UiActionMsg(spec.action));
                    close = true;
                }
            }
            if matches.is_empty() {
                ui.weak("sin coincidencias");
            }
        });
    if close {
        palette.open = false;
    }
}

/// Publica [`UiHoverRes`] al FINAL del pass de egui (encadenado tras TODOS
/// los systems que declaran paneles/ventanas — `workspace_ui` y
/// `editor_panels::editor_panels` —, porque egui solo conoce sus áreas una
/// vez declaradas). `wants_pointer_input` cubre además el arrastre de una
/// ventana/scrollbar que sale del área.
pub fn publish_hover(
    mut contexts: EguiContexts,
    mut hover: ResMut<UiHoverRes>,
    mut modal_open: ResMut<ModalOpenRes>,
    mut free: ResMut<UiFreeAreaRes>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    // Con una ventana modal abierta TODO el ratón es suyo, también sobre el fondo oscurecido.
    let modal = ctx.memory(|m| m.top_modal_layer()).is_some();
    modal_open.0 = modal;
    hover.0 = modal || ctx.is_pointer_over_area() || ctx.wants_pointer_input();
    // Área libre = lo que queda tras los paneles (egui ya lo calcula), en
    // fracciones del viewport. En egui la y crece hacia ABAJO, que es el mismo
    // convenio que espera `FreeArea`.
    let screen = ctx.viewport_rect();
    let avail = ctx.available_rect();
    let (sw, sh) = (screen.width().max(1.0), screen.height().max(1.0));
    free.0 = crate::view_transition::FreeArea {
        size: (avail.width() / sw, avail.height() / sh),
        center_offset: (
            (avail.center().x - screen.center().x) / sw,
            (avail.center().y - screen.center().y) / sh,
        ),
    };
    Ok(())
}

/// Barra COMPACTA superior (7.3): menús a la izquierda (Archivo, Insertar, IA,
/// Ayuda) y, tras un separador, los controles esenciales del flujo — todo en
/// una sola fila para maximizar el área de papel. La IA y los presets viven en
/// el menú «IA» (ceden pantalla al papel); el catálogo de acciones y su
/// superficie primaria son de `ui_panel` (un camino por acción, contrato 4.4).
/// Submenú de un export del patrón: un ítem por perfil visual.
///
/// La elección se hace AQUÍ y no en una preferencia del documento porque el
/// convenio depende del destino del archivo, no del patrón: «Color» es la
/// leyenda de ORIPA, que es lo que otro origamista y otro software esperan ver;
/// «Impresión» va todo en negro con el valle discontinuo, que es lo único que
/// sobrevive a una láser en blanco y negro. Ver `formats::style`.
fn export_menu(
    ui: &mut egui::Ui,
    file_action: &mut crate::file_io::FileActionRes,
    label: &str,
    make: fn(formats::style::ExportProfile) -> crate::file_io::FileAction,
) {
    use formats::style::ExportProfile;
    ui.menu_button(label, |ui| {
        for (profile, text) in [
            (ExportProfile::Color, "Color — convenio ORIPA"),
            (ExportProfile::Print, "Impresión — blanco y negro"),
        ] {
            if ui.button(text).clicked() {
                file_action.0 = Some(make(profile));
                ui.close();
            }
        }
    });
}

/// Una entrada del menú Archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileMenuEntry {
    Item(&'static str, crate::file_io::FileAction),
    Separator,
}

/// Las entradas de la parte de PROYECTO del menú Archivo (los exports de patrón
/// con perfil van aparte, debajo).
///
/// Con un proyecto del almacén abierto, «Abrir proyecto…» y «Guardar proyecto…»
/// desaparecen: abrir es la pantalla de proyectos y guardar es implícito.
/// «Exportar .origami…» es la acción EXPLÍCITA de sacar una copia a un archivo.
/// Sin proyecto del almacén (solo el modo anterior a los proyectos) el menú es el de siempre.
pub fn file_menu_entries(store_mode: bool) -> Vec<FileMenuEntry> {
    use crate::file_io::FileAction;
    use FileMenuEntry::{Item, Separator};
    let mut entries = vec![Item("Nuevo proyecto", FileAction::NewProject)];
    if store_mode {
        entries.push(Item("Exportar .origami…", FileAction::ExportProject));
    } else {
        entries.push(Item("Abrir proyecto…", FileAction::OpenProject));
        entries.push(Item("Guardar proyecto…", FileAction::SaveProject));
    }
    entries.push(Separator);
    entries.push(Item("Importar patrón…", FileAction::ImportPattern));
    entries.push(Item("Pegar patrón…", FileAction::PastePattern));
    entries.push(Item("Exportar FOLD…", FileAction::ExportFold));
    entries
}

/// ¿Está habilitada una entrada del menú Archivo? En solo lectura (T17.1) las que
/// meten un patrón en el documento se apagan; exportar y empezar otro proyecto no
/// cambian el abierto y siguen vivas.
pub fn file_entry_enabled(action: crate::file_io::FileAction, writable: bool) -> bool {
    use crate::file_io::FileAction;
    writable || !matches!(action, FileAction::ImportPattern | FileAction::PastePattern)
}

#[allow(clippy::too_many_arguments)]
fn top_bar(
    ctx: &egui::Context,
    inference: &InferenceStateRes,
    stage: DesignStage,
    editor_feedback: &EditorFeedbackRes,
    cancellable: bool,
    file_action: &mut crate::file_io::FileActionRes,
    generator: &mut crate::generators_ui::EditorGeneratorRes,
    project: &mut crate::project_session::ProjectHeaderParams,
    agents: Option<bool>,
    chat: Option<&mut ChatStatusRes>,
    settings: &mut SettingsRes,
    writer: &mut MessageWriter<UiActionMsg>,
) {
    use crate::file_io::FileAction;
    let generate_enabled =
        ui_panel::generate_button_enabled(matches!(inference.0, InferenceState::Loading));
    let store_mode = project.in_store_mode();
    let writable = project.allows_edits();
    let frame =
        egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin::symmetric(8, 5));
    egui::TopBottomPanel::top("top_bar").frame(frame).show(ctx, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            // «‹ Proyectos» y el estado del guardado: solo con un proyecto abierto.
            project.paint(ui);
            // Archivo (6.5): deja la acción pendiente; el I/O lo ejecuta
            // `file_io::handle_file_actions` en Update.
            ui.menu_button("Archivo", |ui| {
                // El bloque acota el préstamo de `file_action` que toma la
                // clausura; los exports de abajo lo necesitan otra vez.
                {
                    let mut item = |ui: &mut egui::Ui, label: &str, action: FileAction| {
                        let enabled = file_entry_enabled(action, writable);
                        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                            file_action.0 = Some(action);
                            ui.close();
                        }
                    };
                    for entry in file_menu_entries(store_mode) {
                        match entry {
                            FileMenuEntry::Item(label, action) => item(ui, label, action),
                            FileMenuEntry::Separator => {
                                ui.separator();
                            }
                        }
                    }
                }
                ui.separator();
                // Los tres exports del PATRÓN piden perfil, porque el convenio
                // depende del destino del archivo (ver `formats::style`).
                export_menu(ui, file_action, "Exportar PDF", FileAction::ExportPdf);
                export_menu(ui, file_action, "Exportar imagen PNG", FileAction::ExportPng);
                export_menu(ui, file_action, "Exportar SVG", FileAction::ExportSvg);
            });
            // Insertar (6.8): generadores paramétricos.
            // En solo lectura el menú Insertar se ve apagado (T17.1).
            ui.add_enabled_ui(writable, |ui| crate::generators_ui::insert_menu(ui, generator));
            ui.menu_button("Ayuda", |ui| {
                for spec in ui_panel::actions_in(Surface::Ayuda) {
                    if ui.button(spec.label).clicked() {
                        writer.write(UiActionMsg(spec.action));
                        ui.close();
                    }
                }
            });
            ui.separator();
            // La barra de menús quita el aire a los botones: las pestañas lo necesitan.
            ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);
            // Con poco sitio, solo los iconos: el nombre sigue al pasar el ratón.
            let roomy = ui.available_width() > 620.0;
            stage_tabs(ui, stage, roomy, writer);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, icons::SETTINGS, "Ajustes (Ctrl+,)", false).clicked() {
                    settings.open();
                }
                if let Some(running) = agents {
                    let label = if running { "Agentes: en marcha" } else { "Agentes: apagado" };
                    let button = icons::button(ui, icons::AGENTS, label, false);
                    if running {
                        let dot = button.rect.right_top() + egui::vec2(-6.0, 6.0);
                        ui.painter().circle_filled(dot, 3.5, theme::of(ui.ctx()).ok);
                    }
                    if button.clicked() {
                        settings.open_at(Section::Agents);
                    }
                }
                if let Some(chat) = chat {
                    let label = if chat.busy { "Chat: respondiendo" } else { "Chat" };
                    let button = icons::button(ui, icons::CHAT, label, chat.open);
                    if chat.busy && !chat.open {
                        let dot = button.rect.right_top() + egui::vec2(-6.0, 6.0);
                        ui.painter().circle_filled(dot, 3.5, theme::of(ui.ctx()).accent);
                    }
                    if button.clicked() {
                        chat.open = !chat.open;
                    }
                }
                // Sin IA (oculta, ver `ui_panel::AI_ENABLED`) el menú no se pinta.
                if ui_panel::actions_in(Surface::Ia).next().is_some() {
                    ui.menu_button("IA", |ui| {
                        for spec in ui_panel::actions_in(Surface::Ia) {
                            let enabled = spec.action != UiAction::Generate || generate_enabled;
                            if ui.add_enabled(enabled, egui::Button::new(spec.label)).clicked() {
                                writer.write(UiActionMsg(spec.action));
                                ui.close();
                            }
                        }
                    });
                }
                ui.separator();
                toolbar(ui, stage, editor_feedback, cancellable, roomy, writer);
            });
        });
    });
}

/// Las tres pestañas, en el orden del trabajo: forma, pliegues, plegado.
fn stage_tabs(
    ui: &mut egui::Ui,
    stage: DesignStage,
    roomy: bool,
    writer: &mut MessageWriter<UiActionMsg>,
) {
    ui.spacing_mut().item_spacing.x = 2.0;
    for spec in ui_panel::actions_in(Surface::Toolbar).filter(|s| is_tab(s.action)) {
        let active = toolbar_entry(spec.action, stage, false).1;
        let icon = icons::of(spec.action);
        let text = if roomy { icons::with_text(icon, spec.name()) } else { icon.to_string() };
        // Volver a pulsar la pestaña en la que ya se está no hace nada (`ToggleEditor` alterna).
        if ui.selectable_label(active, text).on_hover_text(spec.label).clicked() && !active {
            writer.write(UiActionMsg(spec.action));
        }
    }
}

fn is_tab(action: UiAction) -> bool {
    matches!(action, UiAction::StageTree | UiAction::StagePattern | UiAction::ToggleEditor)
}

/// Las acciones de la pestaña abierta, con su icono. «Simular en 3D» es la principal y lleva
/// texto y color; se tiñe del color de error si el último intento falló.
///
/// Se pinta de DERECHA a IZQUIERDA, así que el catálogo se recorre al revés.
/// `cancellable`: hay algo que «Cancelar» detendría (ver `build_task::cancel_target`).
fn toolbar(
    ui: &mut egui::Ui,
    stage: DesignStage,
    editor_feedback: &EditorFeedbackRes,
    cancellable: bool,
    roomy: bool,
    writer: &mut MessageWriter<UiActionMsg>,
) {
    let specs: Vec<_> = ui_panel::actions_in(Surface::Toolbar)
        .filter(|s| !is_tab(s.action) && s.action != UiAction::OpenSettings)
        .filter(|s| toolbar_entry(s.action, stage, cancellable).0)
        .collect();
    for spec in specs.into_iter().rev() {
        let icon = icons::of(spec.action);
        let clicked = if spec.action == UiAction::BuildFromSketch {
            let mut button = icons::primary(ui, icon, if roomy { spec.name() } else { "" });
            if editor_feedback.0.is_rejected() {
                let p = theme::of(ui.ctx());
                let text = icons::with_text(icon, if roomy { spec.name() } else { "" });
                button = egui::Button::new(egui::RichText::new(text).color(p.error).strong())
                    .stroke(egui::Stroke::new(1.0_f32, p.error));
            }
            // Mientras se calcula, un segundo clic no lanzaría nada (ver `editor_build`): se dice.
            let idle = editor_feedback.0 != BuildFeedback::Computing;
            ui.add_enabled(idle, button).on_hover_text(spec.label).clicked()
        } else {
            icons::button(ui, icon, spec.label, false).clicked()
        };
        if clicked {
            writer.write(UiActionMsg(spec.action));
        }
    }
}

/// Si una acción de la barra se pinta y si está activa, según la pestaña (`stage`) y si hay un
/// cálculo que «Cancelar» detendría (`computing`: la construcción o, en 3D, lo que el 3D calcula).
/// Pura, para poder probarla sin egui.
fn toolbar_entry(action: UiAction, stage: DesignStage, computing: bool) -> (bool, bool) {
    // Plegar es cosa del patrón: en el árbol todavía no hay pliegues.
    let editing = stage == DesignStage::Pattern;
    let viewing = stage == DesignStage::Viewer;
    match action {
        UiAction::StageTree => (true, stage == DesignStage::Tree),
        UiAction::StagePattern => (true, editing),
        UiAction::ToggleEditor => (true, viewing),
        UiAction::BuildFromSketch => (editing, false),
        // Plegado por física: alternativa al rígido, solo en el editor.
        UiAction::FoldPhysics => (editing, false),
        // «Cancelar» solo existe mientras se calcula, en cualquiera de las dos vistas.
        UiAction::CancelBuild => (computing, false),
        // Editar el patrón visible: solo tiene sentido EN 3D.
        UiAction::EditCurrentPattern => (viewing, false),
        UiAction::ToggleFoldPlayback => (viewing, false),
        // Simular física: solo en 3D, como el plegado (8.7).
        UiAction::SimulatePhysics => (viewing, false),
        _ => (true, false),
    }
}

/// Barra de estado inferior: modo activo, pluma del editor, estado de la
/// inferencia y veredicto del último build — la información que antes solo
/// vivía en el log pasa a estar siempre visible.
fn status_bar(
    ctx: &egui::Context,
    inference: &InferenceStateRes,
    editor_feedback: &EditorFeedbackRes,
    stage: DesignStage,
    pen: &EditorPenRes,
    cursor: &EditorCursorRes,
    file_status: &crate::file_io::FileStatusRes,
) -> bool {
    let mut cancel_clicked = false;
    egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(match stage {
                DesignStage::Tree => "Árbol",
                DesignStage::Pattern => "Patrón 2D",
                DesignStage::Viewer => "Vista 3D",
            });
            if let Some(msg) = &file_status.0 {
                ui.separator();
                // Un resumen largo se recorta al ancho que queda (no desborda la ventana) y
                // el texto completo sale al pasar el raton.
                ui.add(egui::Label::new(msg.as_str()).truncate()).on_hover_text(msg.as_str());
            }
            // Mientras se calcula, el sitio es para «Cancelar»: en una ventana estrecha se saldría.
            let computing = editor_feedback.0 == BuildFeedback::Computing;
            if stage == DesignStage::Pattern && !computing {
                // Lectura en vivo del cursor (6.4): la regla más útil.
                if let Some((x, y)) = cursor.0 {
                    ui.separator();
                    ui.monospace(format!("({x:.3}, {y:.3})"));
                }
                ui.separator();
                let p = theme::of(ui.ctx());
                let (label, color) = match pen.0 {
                    SegmentAssignment::Mountain => ("Pluma: montaña", p.mountain),
                    SegmentAssignment::Valley => ("Pluma: valle", p.valley),
                    SegmentAssignment::Cut => ("Pluma: corte", p.cut),
                    SegmentAssignment::Unfolded => ("Pluma: sin plegar", p.reference),
                };
                ui.colored_label(color, label);
            }
            match &inference.0 {
                InferenceState::Idle | InferenceState::Loaded => {}
                InferenceState::Loading => {
                    ui.separator();
                    ui.spinner();
                    ui.label("Generando candidatos…");
                }
                InferenceState::Error(reason) => {
                    ui.separator();
                    ui.colored_label(theme::of(ui.ctx()).warning, format!("IA: {reason}"));
                }
            }
            // «Calculando» es corto y va en la fila; el rechazo y el aviso son
            // texto LARGO y van abajo, ajustados al ancho (ver `feedback_note`).
            match &editor_feedback.0 {
                BuildFeedback::Computing => {
                    ui.separator();
                    ui.spinner();
                    ui.label("Calculando el plegado…");
                    // Misma accion y misma regla de visibilidad que el boton de la barra de
                    // herramientas (`toolbar_entry`): solo existe mientras se calcula.
                    if toolbar_entry(UiAction::CancelBuild, stage, true).0
                        && ui.button("Cancelar").clicked()
                    {
                        cancel_clicked = true;
                    }
                }
                BuildFeedback::Rejected(_)
                | BuildFeedback::EditNote(_)
                | BuildFeedback::NeedsAssignment
                | BuildFeedback::Warning(_)
                | BuildFeedback::Idle
                | BuildFeedback::Built => {}
            }
        });
        // El mensaje del ultimo build, en SU PROPIA FILA y ajustado al ancho: en
        // la misma fila (`ui.horizontal`) una frase larga no se parte y se salia
        // de la ventana, sobre todo en la web y con ventanas estrechas. Va en un
        // area con scroll de alto acotado para que un texto de cientos de
        // caracteres no se coma la pantalla; el texto es COMPLETO, nunca cortado.
        if let Some((kind, text)) = feedback_note(&editor_feedback.0) {
            egui::ScrollArea::vertical()
                .max_height(NOTE_MAX_HEIGHT)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(text).color(kind.color(&theme::of(ui.ctx()))),
                        )
                        .wrap(),
                    );
                });
        }
    });
    cancel_clicked
}

/// Alto maximo de la fila del mensaje antes de pasar a scroll (puntos egui).
const NOTE_MAX_HEIGHT: f32 = 84.0;

/// Gravedad de un mensaje de la barra de estado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteKind {
    /// Rojo: no hay resultado.
    Rejected,
    /// Ambar: hay resultado, con salvedades.
    Warning,
}

impl NoteKind {
    fn color(self, p: &theme::Palette) -> egui::Color32 {
        match self {
            NoteKind::Rejected => p.error,
            NoteKind::Warning => p.warning,
        }
    }
}

/// El texto COMPLETO que la barra enseña para un `BuildFeedback`, con su
/// gravedad; `None` si no hay mensaje de texto que mostrar.
///
/// ROJO solo cuando NO hay resultado; ÁMBAR cuando lo hay con salvedades. Un
/// plegado por física que funcionó pintado de rojo y rotulado «rechazado»
/// enseña a ignorar los avisos.
fn feedback_note(feedback: &BuildFeedback) -> Option<(NoteKind, String)> {
    match feedback {
        BuildFeedback::Rejected(reason) => {
            Some((NoteKind::Rejected, format!("Construir 3D rechazado: {reason}")))
        }
        BuildFeedback::EditNote(text) => Some((NoteKind::Rejected, text.clone())),
        BuildFeedback::NeedsAssignment => Some((
            NoteKind::Warning,
            "Faltan los montes y valles: pulsa Calcular montes y valles".to_string(),
        )),
        BuildFeedback::Warning(reason) => Some((NoteKind::Warning, format!("Aviso: {reason}"))),
        BuildFeedback::Computing | BuildFeedback::Idle | BuildFeedback::Built => None,
    }
}

/// Ventana de ayuda: refleja el estado puro [`HelpOverlay`] y le devuelve el
/// cierre por la `X` de la ventana (única mutación local; `?` y el menú van
/// por [`toggle_help`], el camino común).
fn help_window(ctx: &egui::Context, overlay: &mut HelpOverlay) {
    let mut open = overlay.is_visible();
    egui::Window::new("Atajos de teclado")
        .open(&mut open)
        .resizable(true)
        .default_width(520.0)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let rows: Vec<ui_panel::HelpRow> =
                    ui_panel::help_rows().into_iter().copied().collect();
                ui_panel::help_grid(ui, &rows);
            });
        });
    if open != overlay.is_visible() {
        overlay.toggle();
    }
}

/// `?` (o el ítem de menú / botón "?") alterna la ayuda. SIN gates de vista o
/// gesto: la ayuda debe poder consultarse en cualquier momento. El estado de
/// verdad es [`HelpOverlayRes`] (puro); la ventana egui solo lo refleja.
///
/// Se lee el CARÁCTER `?` (tecla LÓGICA), no una tecla física: en un teclado
/// español es Shift+' y en uno inglés Shift+/, y las dos llegan como `?`. La H,
/// que era la tecla de la ayuda, es ahora la herramienta Mano (como en Figma).
pub fn toggle_help(
    keys: Res<ButtonInput<bevy::input::keyboard::Key>>,
    mut actions: MessageReader<UiActionMsg>,
    mut overlay: ResMut<HelpOverlayRes>,
) {
    let button = actions.read().any(|msg| msg.0 == UiAction::ToggleHelp);
    let pregunta = bevy::input::keyboard::Key::Character("?".into());
    if keys.just_pressed(pregunta) || button {
        overlay.0.toggle();
    }
}

#[cfg(test)]
mod feedback_note_tests {
    use super::*;

    /// El texto largo llega ENTERO a la barra (se ajusta, no se corta) y con la
    /// gravedad correcta.
    #[test]
    fn a_long_warning_is_shown_whole_in_amber() {
        let largo = "palabra ".repeat(80);
        let (kind, text) = feedback_note(&BuildFeedback::Warning(largo.clone())).unwrap();
        assert_eq!(kind, NoteKind::Warning);
        assert_eq!(text, format!("Aviso: {largo}"));
    }

    #[test]
    fn a_rejection_is_red_and_prefixed() {
        let (kind, text) = feedback_note(&BuildFeedback::Rejected("no pliega".into())).unwrap();
        assert_eq!(kind, NoteKind::Rejected);
        assert_eq!(text, "Construir 3D rechazado: no pliega");
    }

    /// Un aviso de EDICION (p. ej. un corte que no abarca el papel) no es un fallo
    /// del 3D: ni lleva el prefijo «Construir 3D rechazado» ni tine el boton.
    #[test]
    fn an_edit_note_has_no_build_prefix_and_is_not_a_rejection() {
        let nota = BuildFeedback::EditNote("Corte inválido: de borde a borde".into());
        assert!(!nota.is_rejected(), "no debe teñir de rojo el botón del 3D");
        let (kind, text) = feedback_note(&nota).unwrap();
        assert_eq!(kind, NoteKind::Rejected);
        assert_eq!(text, "Corte inválido: de borde a borde");
        assert!(!text.contains("Construir 3D"));
    }

    /// Sin asignar: aviso ambar con la salida concreta, sin teñir el boton.
    #[test]
    fn needs_assignment_is_an_amber_note_that_names_the_way_out() {
        let nota = BuildFeedback::NeedsAssignment;
        assert!(!nota.is_rejected());
        let (kind, text) = feedback_note(&nota).unwrap();
        assert_eq!(kind, NoteKind::Warning);
        assert_eq!(text, "Faltan los montes y valles: pulsa Calcular montes y valles");
    }

    /// GARANTIZA (spec fold-3d-responsiveness): «Cancelar» solo existe mientras se calcula, en
    /// cualquiera de las dos vistas; y el resto de la barra no cambia por calcular.
    #[test]
    fn the_cancel_button_exists_only_while_computing() {
        for stage in DesignStage::ORDER {
            assert!(!toolbar_entry(UiAction::CancelBuild, stage, false).0, "en reposo no se ve");
            assert!(toolbar_entry(UiAction::CancelBuild, stage, true).0, "calculando se ve");
        }
        // Lo demás sigue como estaba.
        let (pattern, viewer) = (DesignStage::Pattern, DesignStage::Viewer);
        assert_eq!(toolbar_entry(UiAction::BuildFromSketch, pattern, true), (true, false));
        assert_eq!(toolbar_entry(UiAction::BuildFromSketch, viewer, false), (false, false));
        assert_eq!(toolbar_entry(UiAction::EditCurrentPattern, viewer, true), (true, false));
    }

    /// GARANTIZA: las tres pestañas se ven siempre y solo una está activa; en el árbol no se
    /// ofrece plegar, porque aún no hay pliegues.
    #[test]
    fn the_three_tabs_are_always_there_and_exactly_one_is_active() {
        let tabs = [UiAction::StageTree, UiAction::StagePattern, UiAction::ToggleEditor];
        for (k, stage) in DesignStage::ORDER.into_iter().enumerate() {
            let seen = tabs.map(|t| toolbar_entry(t, stage, false));
            assert!(seen.iter().all(|s| s.0), "{stage:?}");
            assert_eq!(seen.map(|s| s.1), [k == 0, k == 1, k == 2], "{stage:?}");
        }
        for action in [UiAction::BuildFromSketch, UiAction::FoldPhysics] {
            assert!(!toolbar_entry(action, DesignStage::Tree, false).0);
        }
    }

    /// Sin texto que mostrar no se reserva fila: ni calculando, ni en reposo.
    #[test]
    fn states_without_text_reserve_no_row() {
        for f in [BuildFeedback::Idle, BuildFeedback::Built, BuildFeedback::Computing] {
            assert!(feedback_note(&f).is_none());
        }
    }

    // ---- Menú Archivo (T14.6) ----

    fn acciones(entries: &[FileMenuEntry]) -> Vec<crate::file_io::FileAction> {
        entries
            .iter()
            .filter_map(|e| match e {
                FileMenuEntry::Item(_, a) => Some(*a),
                FileMenuEntry::Separator => None,
            })
            .collect()
    }

    fn etiquetas(entries: &[FileMenuEntry]) -> Vec<&'static str> {
        entries
            .iter()
            .filter_map(|e| match e {
                FileMenuEntry::Item(l, _) => Some(*l),
                FileMenuEntry::Separator => None,
            })
            .collect()
    }

    /// PM-IMP-1 / PM-EXP-1: con proyecto del almacén, «Abrir proyecto…» y «Guardar
    /// proyecto…» desaparecen y aparece «Exportar .origami…».
    #[test]
    fn con_proyecto_del_almacen_el_menu_no_ofrece_abrir_ni_guardar_proyecto() {
        use crate::file_io::FileAction;
        let entradas = file_menu_entries(true);
        let acc = acciones(&entradas);
        assert!(!acc.contains(&FileAction::OpenProject));
        assert!(!acc.contains(&FileAction::SaveProject));
        assert!(acc.contains(&FileAction::ExportProject));
        assert!(acc.contains(&FileAction::NewProject));
        let l = etiquetas(&entradas);
        assert!(l.contains(&"Nuevo proyecto") && l.contains(&"Exportar .origami…"), "{l:?}");
        assert!(!l.contains(&"Abrir proyecto…") && !l.contains(&"Guardar proyecto…"));
    }

    /// Los imports de patrón y el export FOLD siguen en los dos menús.
    #[test]
    fn importar_pegar_y_exportar_fold_siguen_en_los_dos_menus() {
        use crate::file_io::FileAction;
        for store_mode in [true, false] {
            let acc = acciones(&file_menu_entries(store_mode));
            for esperada in
                [FileAction::ImportPattern, FileAction::PastePattern, FileAction::ExportFold]
            {
                assert!(acc.contains(&esperada), "{esperada:?} (store_mode={store_mode})");
            }
        }
    }

    /// Sin proyecto del almacén (solo el modo anterior a los proyectos) el menú es el de siempre.
    #[test]
    fn sin_proyecto_del_almacen_el_menu_conserva_abrir_y_guardar() {
        use crate::file_io::FileAction;
        let acc = acciones(&file_menu_entries(false));
        assert!(acc.contains(&FileAction::OpenProject) && acc.contains(&FileAction::SaveProject));
        assert!(!acc.contains(&FileAction::ExportProject));
    }

    /// Ninguna entrada de proyecto es un diálogo: son acciones pendientes que
    /// ejecuta `handle_file_actions` (el camino feliz no pregunta nada).
    #[test]
    fn cada_entrada_de_proyecto_es_una_accion_sin_dialogo_propio() {
        use crate::file_io::FileAction;
        for store_mode in [true, false] {
            for entry in file_menu_entries(store_mode) {
                if let FileMenuEntry::Item(_, action) = entry {
                    assert!(!matches!(
                        action,
                        FileAction::NewProjectDiscard
                            | FileAction::NewProjectExportThenStart
                            | FileAction::NewProjectCancel
                    ));
                }
            }
        }
    }

    /// T17.1: en solo lectura no se puede meter un patrón en el documento, pero sí
    /// exportar o empezar otro proyecto; con el proyecto escribible todo está vivo.
    #[test]
    fn en_solo_lectura_el_menu_apaga_lo_que_modifica_el_documento() {
        use crate::file_io::FileAction;
        for apagada in [FileAction::ImportPattern, FileAction::PastePattern] {
            assert!(!file_entry_enabled(apagada, false), "{apagada:?}");
            assert!(file_entry_enabled(apagada, true), "{apagada:?}");
        }
        for viva in [
            FileAction::NewProject,
            FileAction::ExportProject,
            FileAction::ExportFold,
            FileAction::OpenProject,
        ] {
            assert!(file_entry_enabled(viva, false), "{viva:?}");
        }
    }
}

#[cfg(test)]
mod status_bar_tests {
    use super::*;
    use crate::file_io::FileStatusRes;

    const ANCHO: f32 = 400.0;
    const INICIO: &str = "Se importó una copia de";

    fn largo() -> String {
        format!("{INICIO} «largo.fold» en tu carpeta de proyectos. {}", "palabra ".repeat(40))
    }

    /// Textos pintados que empiezan por el resumen: (posicion, derecha visual, texto).
    fn mensajes(shapes: &[egui::epaint::ClippedShape]) -> Vec<(egui::Pos2, f32)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(egui::Pos2, f32)>) {
            match shape {
                egui::Shape::Text(t) if t.galley.text().starts_with(INICIO) => {
                    out.push((t.pos, t.visual_bounding_rect().right()))
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        shapes.iter().for_each(|s| walk(&s.shape, &mut out));
        out
    }

    /// Un fotograma de la barra de estado del editor con `texto` en una ventana de 400 px.
    fn fotograma(
        ctx: &egui::Context,
        texto: &str,
        t: f64,
        eventos: Vec<egui::Event>,
    ) -> Vec<egui::epaint::ClippedShape> {
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(ANCHO, 300.0));
        let input = egui::RawInput {
            screen_rect: Some(pantalla),
            time: Some(t),
            events: eventos,
            ..Default::default()
        };
        let estado = FileStatusRes(Some(texto.to_string()));
        ctx.run(input, |ctx| {
            status_bar(
                ctx,
                &InferenceStateRes::default(),
                &EditorFeedbackRes::default(),
                DesignStage::Pattern,
                &EditorPenRes(SegmentAssignment::Mountain),
                &EditorCursorRes(None),
                &estado,
            );
        })
        .shapes
    }

    /// Textos pintados que contienen `aguja`: su posicion.
    fn texto_en(shapes: &[egui::epaint::ClippedShape], aguja: &str) -> Option<egui::Pos2> {
        fn walk(shape: &egui::Shape, aguja: &str, out: &mut Option<egui::Pos2>) {
            match shape {
                egui::Shape::Text(t) if t.galley.text().contains(aguja) => {
                    *out = Some(t.visual_bounding_rect().center())
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, aguja, out)),
                _ => {}
            }
        }
        let mut out = None;
        shapes.iter().for_each(|s| walk(&s.shape, aguja, &mut out));
        out
    }

    /// Un fotograma con `feedback`; devuelve lo pintado y si se pulso «Cancelar».
    fn fotograma_con(
        ctx: &egui::Context,
        feedback: BuildFeedback,
        t: f64,
        eventos: Vec<egui::Event>,
    ) -> (Vec<egui::epaint::ClippedShape>, bool) {
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(ANCHO, 300.0));
        let input = egui::RawInput {
            screen_rect: Some(pantalla),
            time: Some(t),
            events: eventos,
            ..Default::default()
        };
        let mut pulsado = false;
        let out = ctx.run(input, |ctx| {
            pulsado = status_bar(
                ctx,
                &InferenceStateRes::default(),
                &EditorFeedbackRes(feedback.clone()),
                DesignStage::Pattern,
                &EditorPenRes(SegmentAssignment::Mountain),
                &EditorCursorRes(None),
                &FileStatusRes(None),
            );
        });
        (out.shapes, pulsado)
    }

    /// GARANTIZA (design D3): junto a «Calculando el plegado…» de la barra de estado hay un
    /// «Cancelar», con la MISMA regla de visibilidad que el de la barra de herramientas (solo
    /// calculando), y pulsarlo pide la MISMA accion.
    #[test]
    fn the_status_bar_offers_cancel_only_while_computing_and_it_clicks() {
        for feedback in [
            BuildFeedback::Idle,
            BuildFeedback::Built,
            BuildFeedback::Warning("aviso".into()),
            BuildFeedback::Computing,
        ] {
            let ctx = egui::Context::default();
            let mut shapes = Vec::new();
            for i in 0..3 {
                shapes = fotograma_con(&ctx, feedback.clone(), f64::from(i) * 0.05, vec![]).0;
            }
            let visible = texto_en(&shapes, "Cancelar").is_some();
            let regla = toolbar_entry(
                UiAction::CancelBuild,
                DesignStage::Pattern,
                feedback == BuildFeedback::Computing,
            )
            .0;
            assert_eq!(visible, regla, "{feedback:?}");
        }
        let ctx = egui::Context::default();
        let mut shapes = Vec::new();
        for i in 0..3 {
            shapes = fotograma_con(&ctx, BuildFeedback::Computing, f64::from(i) * 0.05, vec![]).0;
        }
        let pos = texto_en(&shapes, "Cancelar").expect("calculando: hay boton");
        let boton = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        fotograma_con(&ctx, BuildFeedback::Computing, 0.2, vec![egui::Event::PointerMoved(pos)]);
        fotograma_con(&ctx, BuildFeedback::Computing, 0.25, vec![boton(true)]);
        let (_, pulsado) = fotograma_con(&ctx, BuildFeedback::Computing, 0.3, vec![boton(false)]);
        assert!(pulsado, "pulsarlo pide cancelar");
    }

    fn reposo(ctx: &egui::Context, texto: &str) -> Vec<egui::epaint::ClippedShape> {
        let mut shapes = Vec::new();
        for i in 0..3 {
            shapes = fotograma(ctx, texto, f64::from(i) * 0.05, vec![]);
        }
        shapes
    }

    /// Spec «un resumen largo no se corta sin remedio»: recortado dentro del ancho.
    #[test]
    fn a_long_import_summary_is_truncated_inside_the_window() {
        let ctx = egui::Context::default();
        let msgs = mensajes(&reposo(&ctx, &largo()));
        assert_eq!(msgs.len(), 1, "el resumen se pinta una vez");
        assert!(msgs[0].1 <= ANCHO + 0.5, "el resumen llega a {} px de {ANCHO}", msgs[0].1);
    }

    /// Triangulacion: uno corto cabe entero (no se recorta de mas).
    #[test]
    fn a_short_summary_is_not_cut() {
        let ctx = egui::Context::default();
        let corto = format!("{INICIO} «a.fold».");
        let msgs = mensajes(&reposo(&ctx, &corto));
        assert_eq!(msgs.len(), 1);
        assert!(msgs[0].1 < ANCHO, "{}", msgs[0].1);
    }

    /// Spec: el texto COMPLETO aparece al pasar el raton (un segundo texto: el tooltip).
    #[test]
    fn hovering_the_truncated_summary_shows_the_whole_text() {
        let ctx = egui::Context::default();
        let texto = largo();
        let pos = mensajes(&reposo(&ctx, &texto))[0].0 + egui::vec2(8.0, 4.0);
        let mut shapes = fotograma(&ctx, &texto, 0.2, vec![egui::Event::PointerMoved(pos)]);
        for t in [0.5, 0.9, 1.2, 1.5] {
            shapes = fotograma(&ctx, &texto, t, vec![]);
        }
        // En reposo hay UNO (otro test); con el raton encima aparece el tooltip con el texto.
        assert!(mensajes(&shapes).len() >= 2, "falta el tooltip con el texto entero");
    }
}
