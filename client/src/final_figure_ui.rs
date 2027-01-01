//! Interfaz del plegado completo (cambio `estado-plano-con-capas`): los
//! avisos de por qué no hay pista y el resaltado del problema en el patrón 2D.
//!
//! * Los textos y el detalle de cada aviso; los enseña la vista 3D (`fold_view`).
//! * [`draw_figure_failure_2d`] (gizmos, solo en el editor 2D): marca los sitios del patrón donde
//!   está el problema (rojo si es un error del dibujo, ámbar si es un límite del plegado).
//! * [`figure_focus_on_enter`]: «Ver en el patrón» lleva al 2D con ese sitio enfocado.
//!
//! Dos casos con textos distintos (ver `Notice`): «el patrón tiene un error aquí» (culpa del
//! dibujo) frente a «el plegado completo todavía no está disponible» (límite nuestro: no se culpa
//! a quien dibuja). No hay botón ni vista aparte de la figura final: es lo que se ve con la
//! barra al 100 %.

use bevy::prelude::*;
use bevy_egui::egui;
use figure_protocol::{CulpritGeom, PhaseTag};

use crate::editor_ui::{EditorDocumentRes, EditorFocusRes, EditorModeRes, EditorViewRes};
use crate::final_figure::{notice, FailureItem, FigureFailure, FinalFigureRes, Notice};
use crate::track_stages::{penetration_note, penetration_summary};

/// Cuántos sitios se listan en el panel (el resto se resume: todos van marcados en el patrón).
const MAX_LISTED: usize = 6;

/// Nombre llano de cada fase del cálculo.
pub fn phase_label(phase: PhaseTag) -> &'static str {
    match phase {
        PhaseTag::Overlay => "dibujando el mapa de capas",
        PhaseTag::Problem => "planteando las restricciones",
        PhaseTag::Seed => "sembrando la solución",
        PhaseTag::InitialAssignment => "asignando capas",
        PhaseTag::Components => "separando zonas",
        PhaseTag::Search => "buscando el orden de las capas",
        PhaseTag::Figure => "construyendo la figura",
        PhaseTag::Verify => "comprobando que no se atraviesa",
        // Las del calculo de montes y valles guiado por roles (el lote 10 las muestra).
        PhaseTag::Tables => "estudiando cada vértice",
        PhaseTag::Encode => "planteando el problema",
        PhaseTag::Sat => "eligiendo qué se pliega",
        PhaseTag::Global => "comprobando el orden de las capas",
    }
}

/// Tono de un aviso (el color con que se pinta).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Error del dibujo.
    Error,
    /// Límite del plegado: no es culpa del dibujo.
    Warning,
    /// Calculando.
    Info,
}

/// Título y tono de un aviso.
pub fn notice_title(notice: &Notice) -> (String, Tone) {
    match notice {
        Notice::Computing { stage: Some((k, n)), .. } => {
            (format!("Calculando el plegado: etapa {k} de {n}"), Tone::Info)
        }
        Notice::Computing { .. } => ("Calculando el plegado completo…".to_string(), Tone::Info),
        Notice::PatternError(_) => ("El patrón tiene un error".to_string(), Tone::Error),
        Notice::Approximate { .. } => ("Plegado aproximado".to_string(), Tone::Warning),
        Notice::StageFailed { .. } => ("Plegado parcial".to_string(), Tone::Warning),
        Notice::ApproxStages { .. } => ("Etapas aproximadas".to_string(), Tone::Warning),
        Notice::Refining { stage: Some((k, n)), .. } => {
            (format!("Afinando el movimiento: etapa {k} de {n}"), Tone::Info)
        }
        Notice::Refining { .. } => ("Afinando el movimiento…".to_string(), Tone::Info),
        Notice::Curved { .. } => ("Plegado con curvas".to_string(), Tone::Info),
        Notice::ApproxMotion { .. } => ("Movimiento aproximado".to_string(), Tone::Warning),
    }
}

/// Lo que hay que marcar en el patrón 2D: el tono y los sitios localizados del aviso del patrón
/// de ahora (`None` si no hay nada que marcar).
pub fn marks(figure: &FinalFigureRes) -> Option<(Tone, &[FailureItem])> {
    match notice(&figure.state, &figure.track, figure.current_hash)? {
        Notice::PatternError(failure) => Some((Tone::Error, &failure.items)),
        Notice::Approximate { items, .. }
        | Notice::StageFailed { items, .. }
        | Notice::ApproxStages { items, .. }
            if !items.is_empty() =>
        {
            Some((Tone::Warning, items))
        }
        _ => None,
    }
}

/// Qué marcadores se pintan en el lienzo 2D. Es de VISTA (no viaja con el proyecto) y se reinicia
/// con la sesión.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarksVisibleRes {
    /// «Ver marcas»: los sitios que fallan. Nace visible.
    pub visible: bool,
    /// «Ver también los cruces correctos»: los verdes. Nacen ocultos: parecen puntos elegidos,
    /// tapan los cruces que se quieren editar y no piden hacer nada. Solo cuenta con `visible`.
    pub good: bool,
}

impl Default for MarksVisibleRes {
    fn default() -> Self {
        MarksVisibleRes { visible: true, good: false }
    }
}

/// Lo que hay que PINTAR del aviso de la figura: lo de [`marks`] salvo que «Ver marcas» esté
/// apagado.
pub fn visible_marks(figure: &FinalFigureRes, visible: bool) -> Option<(Tone, &[FailureItem])> {
    if !visible {
        return None;
    }
    marks(figure)
}

pub(crate) fn tone_color(tone: Tone, p: &crate::theme::Palette) -> egui::Color32 {
    match tone {
        Tone::Error => p.error,
        Tone::Warning => p.warning,
        Tone::Info => p.text,
    }
}

/// Qué pidió el usuario en el panel.
pub(crate) enum PanelAction {
    /// «Ver en el patrón», con el punto a enfocar si lo hay.
    ViewInPattern(Option<(f64, f64)>),
    /// «Cancelar» el cálculo en marcha.
    Cancel,
    /// «Calcular de nuevo» lo que se canceló.
    Restart,
    /// «Ir al editor» desde «Faltan los montes y valles»: llega a un editor limpio.
    GoAssign,
}

/// Lo que el panel dice cuando el 3D enseña un modelo que no es el patrón del editor.
pub(crate) fn foreign_note(kind: crate::build_task::ForeignModel) -> String {
    format!(
        "Estás viendo {}, no tu patrón. Para ver el tuyo, vuelve al editor y pulsa Simular en 3D.",
        kind.label()
    )
}

/// Prepara el editor para ASIGNAR: olvida el rechazo y el foco de un intento anterior (si no, el
/// «Detalle del aviso» y la cruz de otro dibujo se quedan colgados) y la nota vieja de la barra.
pub(crate) fn go_assign(
    figure: &mut FinalFigureRes,
    rejection: &mut crate::editor_ui::EditorRejectionRes,
    focus: &mut EditorFocusRes,
    feedback: &mut crate::editor_ui::EditorFeedbackRes,
) {
    figure.focus_on_enter = None;
    rejection.0 = None;
    focus.0 = None;
    feedback.0 = crate::editor::BuildFeedback::Idle;
}

/// El aviso de que el plegado se muestra sin afinar por ser demasiado caro de afinar.
pub const REFINEMENT_COST_NOTICE: &str =
    "Se muestra el plegado sin afinar: con este patrón, afinarlo tardaría demasiado.";

/// El aviso de coste del panel, si toca: se descartó el afinado por caro (`skipped_for_cost`) y
/// no manda la pista (`drives`). Con la pista al mando la barra recorre el plegado certificado y
/// no hay nada «sin afinar» que decir.
pub fn refinement_cost_notice(skipped_for_cost: bool, drives: bool) -> Option<&'static str> {
    (skipped_for_cost && !drives).then_some(REFINEMENT_COST_NOTICE)
}

/// La línea del panel sobre el traspaso: por etapas si la pista las tiene; con una sola etapa, el
/// porcentaje de fotogramas. `None` si no hay nada que decir (o solo hay traspaso en etapas
/// aproximadas, que ya llevan su aviso).
pub(crate) fn penetration_line(track: &engine::fold_track::FoldTrack) -> Option<String> {
    if track.metrics.stages < 2 {
        penetration_summary(&track.metrics)
    } else {
        penetration_note(track)
    }
}

/// El título del aviso cuando al patrón le faltan los montes y valles.
pub const NEEDS_ASSIGNMENT_TITLE: &str = "Faltan los montes y valles";

/// Lo que el panel dice cuando el patrón no trae montes y valles: antes de nada hay que
/// calcularlos (los errores de monte/valle serian ruido: aun no hay asignacion).
pub const NEEDS_ASSIGNMENT: &str = concat!(
    "Este patrón no trae montes y valles (sus colores no lo son). ",
    "Ve al editor y calcúlalos en «Montes y valles», en la barra de herramientas, para que pliegue."
);

/// El aviso de un error del patrón. Si el patron no trae montes y valles, ABRE con esa causa y no
/// lista los errores de asignacion (son ruido: no hay asignacion que juzgar); ya no se listan
/// ni los demas, porque con otra asignacion pueden cambiar. Devuelve lo que pidió el usuario.
pub(crate) fn pattern_error_ui(
    ui: &mut egui::Ui,
    title: &str,
    tone: Tone,
    failure: &FigureFailure,
    unassigned: bool,
) -> Option<PanelAction> {
    if !unassigned {
        return notice_ui(ui, title, tone, &failure.summary, &failure.items, true);
    }
    ui.colored_label(
        tone_color(Tone::Warning, &crate::theme::of(ui.ctx())),
        egui::RichText::new(NEEDS_ASSIGNMENT_TITLE).strong(),
    );
    ui.label(NEEDS_ASSIGNMENT);
    ui.button("Ir al editor")
        .on_hover_text("abre el editor: allí está «Calcular montes y valles»")
        .clicked()
        .then_some(PanelAction::GoAssign)
}

/// Los fallos con el MISMO texto, juntos: una entrada con su recuento en vez de la misma frase
/// repetida (con 529 vértices, seis líneas idénticas no dicen nada).
pub struct ItemGroup<'a> {
    first: &'a FailureItem,
    /// Cuántos fallos comparten el texto.
    pub count: usize,
}

impl<'a> ItemGroup<'a> {
    /// El primero del grupo: a él lleva «Ver» y de él sale el tooltip.
    pub fn first(&self) -> &'a FailureItem {
        self.first
    }
}

/// Agrupa por texto, en el orden de la primera aparición.
pub fn group_items(items: &[FailureItem]) -> Vec<ItemGroup<'_>> {
    let mut groups: Vec<ItemGroup<'_>> = Vec::new();
    for item in items {
        match groups.iter_mut().find(|g| g.first.text == item.text) {
            Some(group) => group.count += 1,
            None => groups.push(ItemGroup { first: item, count: 1 }),
        }
    }
    groups
}

/// Cuánto se atenúa una marca que NO es la enfocada (1.0 = plena).
const UNFOCUSED_EMPHASIS: f32 = 0.3;

/// La intensidad de una marca: con un foco, solo la enfocada va a plena; las demás se atenúan
/// (siguen a la vista, pero ya no compiten con la que se está mirando).
pub fn mark_emphasis(item: &FailureItem, focus: Option<(f64, f64)>) -> f32 {
    let Some((fx, fy)) = focus else {
        return 1.0;
    };
    match item.focus_point() {
        Some((x, y)) if (x - fx).abs() < 1e-9 && (y - fy).abs() < 1e-9 => 1.0,
        _ => UNFOCUSED_EMPHASIS,
    }
}

/// Un aviso con título, resumen y los sitios del patrón. Devuelve lo que pidió el usuario.
pub(crate) fn notice_ui(
    ui: &mut egui::Ui,
    title: &str,
    tone: Tone,
    summary: &str,
    items: &[FailureItem],
    view_button: bool,
) -> Option<PanelAction> {
    ui.colored_label(
        tone_color(tone, &crate::theme::of(ui.ctx())),
        egui::RichText::new(title).strong(),
    );
    // La frase llana se ve; el detalle técnico (si lo hay) solo al pasar el ratón.
    let (plain, detail) = crate::final_figure::split_detail(summary);
    let label = ui.label(without_title(plain, title));
    if let Some(detail) = detail {
        label.on_hover_text(detail);
    }
    let mut action = None;
    let groups = group_items(items);
    for group in groups.iter().take(MAX_LISTED) {
        let item = group.first();
        ui.horizontal_wrapped(|ui| {
            ui.label(&item.text).on_hover_text(&item.detail);
            if group.count > 1 {
                ui.weak(format!("{} sitios", group.count));
            }
            if let Some(p) = item.focus_point() {
                // Con un solo sitio ya está el botón de abajo.
                let only = view_button && groups.len() == 1;
                if !only
                    && ui
                        .small_button("Ver")
                        .on_hover_text("lleva al patrón, a este sitio")
                        .clicked()
                {
                    action = Some(PanelAction::ViewInPattern(Some(p)));
                }
            } else {
                ui.weak("(sin ubicación)");
            }
        });
    }
    if groups.len() > MAX_LISTED {
        let rest: usize = groups[MAX_LISTED..].iter().map(|g| g.count).sum();
        ui.weak(format!("… y {rest} más (todos están marcados en el patrón)"));
    }
    if view_button
        && ui
            .button("Ver en el patrón")
            .on_hover_text("abre el editor con el error marcado")
            .clicked()
    {
        let first = items.iter().find_map(|i| i.focus_point());
        action = Some(PanelAction::ViewInPattern(first));
    }
    action
}

/// El resumen sin repetir el título que ya lleva encima.
fn without_title(summary: &str, title: &str) -> String {
    let rest = summary.strip_prefix(title).and_then(|r| r.strip_prefix(": "));
    let Some(rest) = rest else { return summary.to_string() };
    let mut chars = rest.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// En el editor 2D: marca los sitios del problema mientras el patrón siga siendo el del aviso.
pub fn draw_figure_failure_2d(
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    figure: Res<FinalFigureRes>,
    focus: Res<EditorFocusRes>,
    visible: Res<MarksVisibleRes>,
    time: Res<Time>,
    mut gizmos: Gizmos,
) {
    if !mode.0 {
        return;
    }
    let Some((tone, items)) = visible_marks(&figure, visible.visible) else {
        return;
    };
    paint_marks(
        &mut gizmos,
        document.0.paper_size() as f32,
        time.elapsed_secs(),
        tone,
        items,
        focus.0,
    );
}

/// Pinta en el lienzo 2D los sitios de un aviso (puntos, segmentos, polígonos) con el pulso del
/// tono. Lo comparten el aviso de la figura y el del cálculo de montes y valles. Con `focus`
/// (el sitio que se está mirando) solo ese va a plena intensidad: el resto se atenúa.
pub fn paint_marks(
    gizmos: &mut Gizmos,
    size: f32,
    elapsed: f32,
    tone: Tone,
    items: &[FailureItem],
    focus: Option<(f64, f64)>,
) {
    let lift = Vec3::Y * (size * 0.003);
    let radius = size * 0.012;
    let pulse = 0.65 + 0.35 * (elapsed * 4.0).sin().abs();
    let fade = 0.5 * (1.0 - pulse);
    let pulsing = match tone {
        Tone::Warning => Color::srgb(1.0, 0.65 + fade * 0.3, 0.1 + fade),
        _ => Color::srgb(1.0, 0.2 + fade, 0.2 + fade),
    };
    let at = |p: &[f64; 2]| crate::editor::paper_point_to_render((p[0], p[1])) + lift;
    for item in items {
        // Los gizmos no mezclan alfa de forma fiable: se atenúa hacia el papel.
        let color = crate::editor_ui::dim_toward_paper(pulsing, mark_emphasis(item, focus));
        match &item.geom {
            CulpritGeom::Point(p) => {
                let c = at(p);
                gizmos.sphere(c, radius, color);
                gizmos.line(c - Vec3::X * radius * 1.8, c + Vec3::X * radius * 1.8, color);
                gizmos.line(c - Vec3::Z * radius * 1.8, c + Vec3::Z * radius * 1.8, color);
            }
            CulpritGeom::Segment([a, b]) => {
                gizmos.line(at(a), at(b), color);
                gizmos.sphere(at(a), radius * 0.6, color);
                gizmos.sphere(at(b), radius * 0.6, color);
            }
            CulpritGeom::Polygon(points) => {
                for (i, p) in points.iter().enumerate() {
                    gizmos.line(at(p), at(&points[(i + 1) % points.len()]), color);
                }
            }
            CulpritGeom::None => {}
        }
    }
}

/// Al llegar al editor desde «Ver en el patrón»: enfoca el sitio (cruz del foco) y centra la
/// vista en él, conservando el zoom y el giro. Se consume una vez.
pub fn figure_focus_on_enter(
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    mut figure: ResMut<FinalFigureRes>,
    mut focus: ResMut<EditorFocusRes>,
    mut view: ResMut<EditorViewRes>,
) {
    if !mode.0 || figure.focus_on_enter.is_none() {
        return;
    }
    let Some(point) = figure.focus_on_enter.take() else {
        return;
    };
    focus.0 = Some(point);
    view.0 = Some(crate::mv_assign_ui::center_view_on(view.0, document.0.paper_extent(), point));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA el aviso de coste: solo cuando se descartó el afinado por caro Y no
    /// gobierna la pista (con la pista al mando no hay plegado sin afinar que
    /// avisar), y en español llano, sin jerga del motor.
    #[test]
    fn el_aviso_de_coste_solo_sale_si_se_descarto_por_caro_y_no_manda_la_pista() {
        assert_eq!(refinement_cost_notice(true, false), Some(REFINEMENT_COST_NOTICE));
        assert_eq!(refinement_cost_notice(true, true), None, "gobierna la pista");
        assert_eq!(refinement_cost_notice(false, false), None, "no se descartó por coste");
        assert_eq!(refinement_cost_notice(false, true), None);
        assert_eq!(
            REFINEMENT_COST_NOTICE,
            "Se muestra el plegado sin afinar: con este patrón, afinarlo tardaría demasiado."
        );
        for jerga in ["NEB", "XPBD", "BVH", "CCD"] {
            assert!(!REFINEMENT_COST_NOTICE.contains(jerga), "jerga: {jerga}");
        }
    }
    use bevy::ecs::system::RunSystemOnce;
    use editor_core::document::EditorDocument;

    /// 10.8b — GARANTIZA (prueba manual web): con un patron SIN montes y valles el panel
    /// «Plegado» abre con el mensaje de calcularlos en el editor y NO lista los errores de
    /// asignacion (ruido: no hay asignacion); con montes y valles lista lo de siempre.
    #[test]
    fn sin_montes_y_valles_el_panel_lo_dice_y_no_lista_errores_de_asignacion() {
        use crate::final_figure::{Blame, FigureFailure};
        let failure = FigureFailure {
            blame: Blame::Pattern,
            summary: "El patrón tiene un error: 217 vértices tienen mal la asignación monte/valle."
                .to_string(),
            items: vec![FailureItem {
                text: "En este vértice las montañas y los valles no cuadran".into(),
                detail: String::new(),
                geom: CulpritGeom::Point([1.0, 1.0]),
            }],
        };
        let pintado = |unassigned: bool| -> Vec<String> {
            let ctx = egui::Context::default();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 600.0));
            let run = || {
                ctx.run(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        pattern_error_ui(
                            ui,
                            "El patrón tiene un error",
                            Tone::Error,
                            &failure,
                            unassigned,
                        );
                    });
                })
            };
            run();
            let mut out = Vec::new();
            fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
                match shape {
                    egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                    _ => {}
                }
            }
            run().shapes.iter().for_each(|s| walk(&s.shape, &mut out));
            out
        };
        let sin = pintado(true);
        assert!(sin.iter().any(|x| x == NEEDS_ASSIGNMENT_TITLE), "{sin:?}");
        assert!(sin.iter().any(|x| x.contains("«Montes y valles», en la barra")), "{sin:?}");
        assert!(
            !sin.iter().any(|x| x.contains("mal la asignación") || x.contains("no cuadran")),
            "ningun error de asignacion: {sin:?}"
        );
        let con = pintado(false);
        assert!(con.iter().any(|x| x.contains("217 vértices tienen mal la asignación")), "{con:?}");
        assert!(con.iter().any(|x| x.contains("no cuadran")), "{con:?}");
        assert!(!con.iter().any(|x| x == NEEDS_ASSIGNMENT_TITLE), "{con:?}");
    }

    /// GARANTIZA (decisión 1): «Ir al editor» desde el 3D sin asignar llega a un editor LIMPIO:
    /// sin el «Detalle del aviso» de un intento anterior, sin foco, sin sitio pendiente y sin el
    /// rechazo viejo en la barra.
    #[test]
    fn go_assign_clears_rejection_and_focus() {
        use crate::editor::BuildFeedback;
        use crate::editor_ui::{EditorFeedbackRes, EditorRejectionRes, RejectionInfo};
        let mut figure = FinalFigureRes::default();
        figure.focus_on_enter = Some((1.0, 2.0));
        let mut rejection = EditorRejectionRes(Some(RejectionInfo {
            warning: false,
            summary: "viejo".into(),
            items: vec![("x".into(), Some((1.0, 1.0)))],
        }));
        let mut focus = EditorFocusRes(Some((3.0, 3.0)));
        let mut feedback = EditorFeedbackRes(BuildFeedback::Rejected("viejo".into()));
        go_assign(&mut figure, &mut rejection, &mut focus, &mut feedback);
        assert!(rejection.0.is_none());
        assert!(focus.0.is_none());
        assert!(figure.focus_on_enter.is_none());
        assert_eq!(feedback.0, BuildFeedback::Idle);
    }

    /// GARANTIZA (#6): con una forma ajena a la vista el panel dice QUÉ se ve y cómo llegar a
    /// «tu patrón», sin jerga.
    #[test]
    fn the_panel_names_the_foreign_model_and_the_way_to_your_pattern() {
        use crate::build_task::ForeignModel;
        for kind in [ForeignModel::Preset, ForeignModel::Candidate, ForeignModel::Generated] {
            let text = foreign_note(kind);
            assert!(text.starts_with("Estás viendo "), "{text}");
            assert!(text.contains(kind.label()), "{text}");
            assert!(text.contains("Simular en 3D"), "{text}");
        }
    }

    /// GARANTIZA: cada fase del cálculo tiene un nombre llano distinto y no vacío.
    #[test]
    fn every_phase_has_its_own_plain_label() {
        let all = [
            PhaseTag::Overlay,
            PhaseTag::Problem,
            PhaseTag::Seed,
            PhaseTag::InitialAssignment,
            PhaseTag::Components,
            PhaseTag::Search,
            PhaseTag::Figure,
            PhaseTag::Verify,
            PhaseTag::Tables,
            PhaseTag::Encode,
            PhaseTag::Sat,
            PhaseTag::Global,
        ];
        let labels: std::collections::HashSet<_> = all.iter().map(|p| phase_label(*p)).collect();
        assert_eq!(labels.len(), all.len());
    }

    /// GARANTIZA: «Ver en el patrón» enfoca el sitio y lo consume UNA vez; en la vista 3D no
    /// hace nada (el foco espera a llegar al editor).
    #[test]
    fn focus_on_enter_applies_once_and_only_in_the_editor() {
        let mut world = World::new();
        world.insert_resource(EditorModeRes(false));
        world.insert_resource(EditorDocumentRes(EditorDocument::default()));
        let mut figure = FinalFigureRes::default();
        figure.focus_on_enter = Some((0.25, 0.75));
        world.insert_resource(figure);
        world.init_resource::<EditorFocusRes>();
        world.init_resource::<EditorViewRes>();
        world.run_system_once(figure_focus_on_enter).unwrap();
        assert!(world.resource::<EditorFocusRes>().0.is_none(), "en 3D espera");
        assert!(world.resource::<FinalFigureRes>().focus_on_enter.is_some());
        world.resource_mut::<EditorModeRes>().0 = true;
        world.run_system_once(figure_focus_on_enter).unwrap();
        assert_eq!(world.resource::<EditorFocusRes>().0, Some((0.25, 0.75)));
        assert!(world.resource::<EditorViewRes>().0.is_some(), "la vista se centra");
        assert!(world.resource::<FinalFigureRes>().focus_on_enter.is_none(), "consumido");
    }

    /// GARANTIZA: el resumen no repite el título; si no lo lleva, queda igual.
    #[test]
    fn the_summary_does_not_repeat_the_title() {
        let title = "El patrón tiene un error";
        let shown = without_title("El patrón tiene un error: hay un hueco.", title);
        assert_eq!(shown, "Hay un hueco.");
        assert_eq!(without_title("Otra cosa.", title), "Otra cosa.");
    }

    /// GARANTIZA: cada aviso tiene su título y su tono: el error del dibujo no se confunde con el
    /// plegado aproximado ni con el cálculo en marcha.
    #[test]
    fn each_notice_has_its_own_title_and_tone() {
        let failure =
            crate::final_figure::failure_of_planar(&engine::planar::PlanarError::Disconnected);
        let computing = Notice::Computing { progress: 0.1, phase: None, stage: None };
        let approx = Notice::Approximate { summary: "s", items: &[] };
        assert_eq!(
            notice_title(&computing),
            ("Calculando el plegado completo…".to_string(), Tone::Info)
        );
        assert_eq!(notice_title(&Notice::PatternError(&failure)).1, Tone::Error);
        assert_eq!(notice_title(&approx), ("Plegado aproximado".to_string(), Tone::Warning));
    }

    /// GARANTIZA: con una pista por etapas el título dice en qué etapa va («etapa k de N»), y la
    /// etapa que no salió tiene su propio aviso ámbar.
    #[test]
    fn the_staged_computation_says_which_stage_it_is_on() {
        let staged = Notice::Computing { progress: 0.4, phase: None, stage: Some((3, 9)) };
        assert_eq!(
            notice_title(&staged),
            ("Calculando el plegado: etapa 3 de 9".to_string(), Tone::Info)
        );
        let failed = Notice::StageFailed { summary: "s", items: &[] };
        assert_eq!(notice_title(&failed), ("Plegado parcial".to_string(), Tone::Warning));
    }

    /// GARANTIZA: la línea del traspaso aparece solo si hay etapas con traspaso (o, con una sola
    /// etapa, fotogramas con traspaso) y nunca nombra el color rojo.
    #[test]
    fn the_penetration_line_appears_only_with_penetrating_stages_and_is_not_red() {
        let base = |stages: u32, pen_frames: u32| engine::fold_track::FoldTrack {
            status: engine::fold_track::TrackStatus::Complete,
            metrics: engine::fold_track::TrackMetrics {
                stages,
                frames: 10,
                pen_frames,
                pen_measured: true,
                ..Default::default()
            },
            diagonal: 1.0,
            paper: vec![],
            triangles: vec![],
            tri_face: vec![],
            frames: vec![],
            fold_t: vec![],
            arc: vec![],
            pen_offsets: vec![],
            pen_tris: vec![],
        };
        let single = penetration_line(&base(1, 2)).expect("una etapa con traspaso");
        assert!(
            single.contains("atraviesa") && !single.to_lowercase().contains("rojo"),
            "{single}"
        );
        assert_eq!(penetration_line(&base(1, 0)), None, "sin traspaso no hay línea");
        // varias etapas pero sin ninguna etapa física con traspaso (p. ej. solo aproximadas)
        assert_eq!(penetration_line(&base(3, 2)), None);
    }

    /// GARANTIZA: los pliegues de la etapa que no salió se marcan en el patrón en ÁMBAR.
    #[test]
    fn the_failed_stage_creases_are_marked_in_amber() {
        use crate::final_figure::{Approximation, FigureState, TrackState};
        use crate::track_view::TrackPose;
        let item = FailureItem {
            text: "t".into(),
            detail: String::new(),
            geom: CulpritGeom::Segment([[0.0, 0.0], [1.0, 1.0]]),
        };
        let track = engine::fold_track::FoldTrack {
            status: engine::fold_track::TrackStatus::Complete,
            metrics: Default::default(),
            diagonal: 1.0,
            paper: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            triangles: vec![[0, 1, 2]],
            tri_face: vec![0],
            frames: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            fold_t: vec![1.0],
            arc: vec![1.0],
            pen_offsets: vec![],
            pen_tris: vec![],
        };
        let pose = TrackPose::of(&track).unwrap();
        let mesh = std::sync::Arc::new(figure_protocol::FigureMesh {
            thickness: 0.01,
            points: vec![],
            nodes: vec![],
            triangles: vec![],
            face_flipped: vec![],
            notes: vec![],
            stats: Default::default(),
            bar_strain: None,
        });
        let mut figure = FinalFigureRes::default();
        figure.state = FigureState::Ready { hash: 7, mesh };
        figure.current_hash = Some(7);
        figure.track = TrackState::Partial {
            hash: 7,
            track: std::sync::Arc::new(track),
            pose,
            why: Approximation { summary: "s".into(), items: vec![item] },
        };
        let (tone, items) = marks(&figure).expect("la etapa que no salio se marca");
        assert_eq!((tone, items.len()), (Tone::Warning, 1));
    }

    /// GARANTIZA: en el patrón 2D solo se marca un problema LOCALIZADO del patrón de ahora: rojo
    /// si es un error del dibujo, ámbar si es un límite del plegado; nada si no hay sitios, si es
    /// de otro patrón o si ya hay pista completa.
    #[test]
    fn only_current_located_problems_are_marked_in_the_pattern() {
        use crate::final_figure::{failure_of_planar, Approximation, FigureState, TrackState};
        use engine::planar::PlanarError;
        let located = failure_of_planar(&PlanarError::DanglingCrease { x: 0.25, y: 0.5 });
        let mut figure = FinalFigureRes::default();
        figure.state = FigureState::Failed { hash: 7, failure: located };
        figure.current_hash = Some(7);
        let (tone, items) = marks(&figure).expect("error localizado");
        assert_eq!((tone, items.len()), (Tone::Error, 1));
        figure.current_hash = Some(8);
        assert!(marks(&figure).is_none(), "patron cambiado");
        figure.current_hash = Some(7);
        figure.state =
            FigureState::Failed { hash: 7, failure: failure_of_planar(&PlanarError::Disconnected) };
        let (_, items) = marks(&figure).expect("hay aviso del patron");
        assert!(items.iter().all(|i| i.focus_point().is_none()), "sin ubicacion: nada que pintar");
        let item = FailureItem {
            text: "t".into(),
            detail: String::new(),
            geom: CulpritGeom::Segment([[0.0, 0.0], [1.0, 1.0]]),
        };
        let mesh = std::sync::Arc::new(figure_protocol::FigureMesh {
            thickness: 0.01,
            points: vec![],
            nodes: vec![],
            triangles: vec![],
            face_flipped: vec![],
            notes: vec![],
            stats: Default::default(),
            bar_strain: None,
        });
        figure.state = FigureState::Ready { hash: 7, mesh };
        figure.track = TrackState::Approximate {
            hash: 7,
            why: Approximation { summary: "s".into(), items: vec![item] },
        };
        let (tone, items) = marks(&figure).expect("pliegues que no abren");
        assert_eq!((tone, items.len()), (Tone::Warning, 1));
        figure.track = TrackState::Approximate {
            hash: 7,
            why: Approximation { summary: "s".into(), items: vec![] },
        };
        assert!(marks(&figure).is_none(), "sin sitios no hay marca");
    }

    fn punto(text: &str, x: f64, y: f64) -> FailureItem {
        FailureItem {
            text: text.into(),
            detail: format!("detalle {x}"),
            geom: CulpritGeom::Point([x, y]),
        }
    }

    /// GARANTIZA (#11): los fallos con el mismo texto son UNA entrada con su recuento, en el
    /// orden de la primera aparición, y su «Ver» lleva al primero.
    #[test]
    fn group_items_counts_repeats_in_first_seen_order() {
        let mut items: Vec<FailureItem> =
            (0..529).map(|i| punto("vértice sin giro", i as f64, 0.5)).collect();
        items.insert(3, punto("otro fallo", 9.0, 9.0));
        let groups = group_items(&items);
        assert_eq!(groups.len(), 2, "dos textos distintos, dos entradas");
        assert_eq!(groups[0].count, 529);
        assert_eq!(groups[0].first().focus_point(), Some((0.0, 0.5)), "el primero de su texto");
        assert_eq!((groups[1].count, groups[1].first().text.as_str()), (1, "otro fallo"));
        assert!(group_items(&[]).is_empty());
    }

    /// GARANTIZA (#11): con un foco, solo el enfocado va a plena opacidad; sin foco, todos.
    #[test]
    fn mark_emphasis_keeps_only_the_focused_one_at_full_strength() {
        let a = punto("t", 0.25, 0.25);
        let b = punto("t", 0.75, 0.25);
        assert_eq!(mark_emphasis(&a, None), 1.0);
        assert_eq!(mark_emphasis(&b, None), 1.0);
        assert_eq!(mark_emphasis(&a, Some((0.25, 0.25))), 1.0);
        let dim = mark_emphasis(&b, Some((0.25, 0.25)));
        assert!(dim < 1.0 && dim > 0.0, "los demás se atenúan, no desaparecen: {dim}");
    }

    /// GARANTIZA (#20): con «Ver marcas» apagado no se pinta NINGUNA marca de fallo, y el estado
    /// de arranque es VISIBLE.
    #[test]
    fn marks_hidden_paints_nothing() {
        use crate::final_figure::{failure_of_planar, FigureState};
        use engine::planar::PlanarError;
        assert!(MarksVisibleRes::default().visible, "nace visible");
        let mut figure = FinalFigureRes::default();
        figure.state = FigureState::Failed {
            hash: 7,
            failure: failure_of_planar(&PlanarError::DanglingCrease { x: 0.25, y: 0.5 }),
        };
        figure.current_hash = Some(7);
        assert_eq!(visible_marks(&figure, true).map(|(_, items)| items.len()), Some(1));
        assert!(visible_marks(&figure, false).is_none(), "apagadas: nada que pintar");
    }
}
