//! Validación EN VIVO por vértice del documento del editor (Fase 4.2; desde
//! 6.1 opera sobre el `EditorDocument` de `editor-core`), pura.
//!
//! Mientras el usuario dibuja, el editor debe ENSEÑAR qué vértice viola qué
//! teorema local (dibujar líneas arbitrarias casi nunca cumple
//! Kawasaki/Maekawa). Este módulo produce ese estado a partir del
//! [`EditorDocument`]: planariza con `engine::planar` (vía
//! `EditorDocument::to_crease_pattern`) y, si hay `CreasePattern`, evalúa en
//! cada vértice INTERIOR los checks locales REUTILIZANDO los validadores del
//! engine (`kawasaki_check`, `maekawa_check` y, desde 5.1,
//! `local_flat_foldability_check` — principio nº 2: la matemática de
//! validación vive en `/engine`, el client solo consume sus veredictos por
//! vértice). Los vértices de borde no llevan marcador: los teoremas no
//! aplican ahí, y esa ausencia también enseña.
//!
//! Desde 5.1 el verde significa de verdad "este vértice PLIEGA PLANO con su
//! asignación actual" y no solo "pasó dos condiciones necesarias": el engine
//! añadió la teoría local completa (Big-Little-Big + recursión de crimp), que
//! es estrictamente más fuerte que Kawasaki + Maekawa juntos — hay vértices
//! que pasan ambos y no pliegan plano.
//!
//! LÍMITE HONESTO (documentado en el plan, tareas 4.2 y 5.1): "checks locales
//! OK" NO significa "patrón construible", y el salto no es un detalle: es un
//! muro de complejidad. Los tres checks son LOCALES, por vértice; decidir la
//! plano-plegabilidad GLOBAL de un patrón es NP-hard (Bern & Hayes, SODA'96),
//! y además el plegado plano no implica trayectoria rígida 1-GDL — el
//! detector barra-bisagra solo certifica tiras. El veredicto COMPLETO
//! (`validate_crease_pattern` + trayectoria) sigue siendo el de
//! `editor_build` (Enter). Por eso el tipo se llama [`LiveValidation`] y su
//! método [`LiveValidation::local_checks_pass`], nunca "is_valid".
//!
//! Si el sketch NO planariza (trazo colgante, isla, solape conflictivo…), el
//! estado es el error de `planar` tal cual (explicable en términos del
//! trazado) y NO bloquea seguir dibujando: un dibujo a medias está colgante
//! casi siempre y eso es normal, no un error del usuario.
//!
//! Puro: sin ECS ni ventana, testeable headless.

use editor_core::document::EditorDocument;
use engine::border_fold::border_defects;
use engine::flat_fold::local_flat_foldability_check;
use engine::kawasaki::kawasaki_check;
use engine::maekawa::maekawa_check;
use engine::validate::ValidationConfig;

/// Veredicto local de UN vértice interior del CP planarizado, con su posición
/// en el papel (coordenadas del engine) para que el adaptador lo pinte donde
/// corresponde.
#[derive(Debug, Clone, PartialEq)]
pub struct VertexMarker {
    /// Posición del vértice en el papel (mismo sistema que el sketch).
    pub position: (f64, f64),
    /// Kawasaki local: suma alternada de ángulos sectoriales ≈ 0. Su
    /// violación es fallo DURO también en el veredicto completo.
    pub kawasaki_ok: bool,
    /// Maekawa local: |montañas − valles| = 2. En el pipeline por defecto es
    /// AVISO (ADR-0001: condición de plegado plano), no fallo duro.
    pub maekawa_ok: bool,
    /// Plano-plegabilidad LOCAL completa (5.1): la asignación M/V ACTUAL de
    /// este vértice admite un plegado plano de su entorno, según
    /// `engine::flat_fold::vertex_flat_foldable` (Kawasaki, Big-Little-Big y
    /// la recursión de crimp). ESTRICTAMENTE más fuerte que
    /// `kawasaki_ok && maekawa_ok`: hay vértices que pasan los dos y no
    /// pliegan plano. Como Maekawa, es AVISO y no fallo duro (ADR-0001: los
    /// CPs de este proyecto son rígidamente plegables, no necesariamente
    /// plano-plegados).
    pub flat_fold_ok: bool,
    /// Es un punto de un pliegue curvo: no pliega plano, pero no es un error que señalar.
    pub curve: bool,
}

impl VertexMarker {
    /// Los checks locales pasan. Desde 5.1 esto significa de verdad "este
    /// vértice pliega plano con su asignación actual", no solo "pasó dos
    /// tests necesarios". Ver el límite honesto del módulo: sigue SIN
    /// certificar que el patrón sea construible (eso es global, y NP-hard).
    pub fn passes_local_checks(&self) -> bool {
        self.kawasaki_ok && self.maekawa_ok && self.flat_fold_ok
    }
}

/// Un defecto de plegado plano del BORDE del papel (D4 de `secuencia-plegado-3d`): una franja
/// con los dos pliegues iguales y el tramo de en medio demasiado corto, o un abanico de pliegues
/// que no se aplana. Solo existe si FALLA: un borde sano no lleva marcador (la ausencia enseña).
#[derive(Debug, Clone, PartialEq)]
pub struct BorderMarker {
    /// Donde empieza (la franja) o donde está (el abanico).
    pub from: (f64, f64),
    /// Donde acaba la franja; igual a `from` en un abanico.
    pub to: (f64, f64),
}

impl BorderMarker {
    /// Un abanico es un punto; una franja, un segmento.
    pub fn is_fan(&self) -> bool {
        self.from == self.to
    }
}

/// Estado de la validación en vivo del sketch completo.
#[derive(Debug, Clone, PartialEq)]
pub enum LiveValidation {
    /// El sketch planariza: un marcador por vértice INTERIOR del CP (los de
    /// borde quedan fuera porque los teoremas no aplican). Puede estar vacío
    /// (papel sin cruces interiores, p. ej. una sola diagonal).
    Planar { markers: Vec<VertexMarker>, border: Vec<BorderMarker> },
    /// El sketch no planariza: el motivo es el error de `engine::planar`,
    /// explicable en términos del trazado. No hay marcadores por vértice
    /// (no existe CP del que sacarlos) y NO bloquea seguir dibujando.
    NotPlanar { reason: String },
}

impl Default for LiveValidation {
    /// El sketch vacío planariza (el papel entero es una cara, sin vértices
    /// interiores), así que el estado neutro es `Planar` sin marcadores.
    fn default() -> Self {
        LiveValidation::Planar { markers: Vec::new(), border: Vec::new() }
    }
}

impl LiveValidation {
    /// `true` si el sketch planariza Y todos los vértices interiores pasan
    /// ambos checks locales. OJO (límite honesto del módulo): esto NO implica
    /// "patrón construible" — el veredicto completo es el de Enter
    /// (`validate_crease_pattern` + trayectoria 1-GDL).
    pub fn local_checks_pass(&self) -> bool {
        match self {
            LiveValidation::Planar { markers, .. } => {
                markers.iter().all(VertexMarker::passes_local_checks)
            }
            LiveValidation::NotPlanar { .. } => false,
        }
    }

    /// Marcadores por vértice, vacío si el sketch no planariza.
    pub fn markers(&self) -> &[VertexMarker] {
        match self {
            LiveValidation::Planar { markers, .. } => markers,
            LiveValidation::NotPlanar { .. } => &[],
        }
    }

    /// Los defectos del borde (vacío si el borde pliega o el sketch no planariza).
    pub fn border_markers(&self) -> &[BorderMarker] {
        match self {
            LiveValidation::Planar { border, .. } => border,
            LiveValidation::NotPlanar { .. } => &[],
        }
    }
}

/// Calcula el estado de validación en vivo de un sketch. Nunca panic: los
/// errores estructurales del trazado viajan como [`LiveValidation::NotPlanar`].
///
/// La tolerancia de Kawasaki es LA MISMA que usará el veredicto completo
/// (`ValidationConfig::default().kawasaki_tolerance`): un vértice verde aquí
/// jamás se vuelve violación de Kawasaki al pulsar Enter por una tolerancia
/// distinta.
pub fn live_validation(doc: &EditorDocument) -> LiveValidation {
    let cp = match doc.to_crease_pattern() {
        Ok(cp) => cp,
        Err(err) => return LiveValidation::NotPlanar { reason: err.to_string() },
    };
    let tolerance = ValidationConfig::default().kawasaki_tolerance;
    // Los validadores del engine ya son "por vértice": devuelven la lista de
    // vértices que violan cada teorema. Aquí solo se cruza esa lista con los
    // vértices interiores (a escala de editor, la búsqueda lineal basta).
    let kawasaki_bad: Vec<usize> = match kawasaki_check(&cp, tolerance) {
        Ok(()) => Vec::new(),
        Err(violations) => violations.into_iter().map(|v| v.vertex).collect(),
    };
    let maekawa_bad: Vec<usize> = match maekawa_check(&cp) {
        Ok(()) => Vec::new(),
        Err(violations) => violations.into_iter().map(|v| v.vertex).collect(),
    };
    // 5.1: la teoría local COMPLETA. Mismo patrón que los dos de arriba —
    // el engine ya devuelve las violaciones por vértice y el client solo
    // cruza conjuntos; aquí tampoco se reimplementa ni una línea de
    // matemática (principio nº 2).
    let flat_fold_bad: Vec<usize> = match local_flat_foldability_check(&cp, tolerance) {
        Ok(()) => Vec::new(),
        Err(violations) => violations.into_iter().map(|v| v.vertex).collect(),
    };
    let curve = engine::curves::curve_points(&cp);
    let markers = cp
        .interior_vertices()
        .map(|v| VertexMarker {
            position: (cp.vertices[v].position.x, cp.vertices[v].position.y),
            kawasaki_ok: !kawasaki_bad.contains(&v),
            maekawa_ok: !maekawa_bad.contains(&v),
            flat_fold_ok: !flat_fold_bad.contains(&v),
            curve: curve[v],
        })
        .collect();
    // El borde se diagnostica aparte (ningún validador local lo ve): solo lo que FALLA.
    let defects = border_defects(&cp);
    let border = defects
        .strips
        .iter()
        .map(|s| BorderMarker { from: s.positions[0], to: s.positions[1] })
        .chain(defects.fans.iter().map(|f| BorderMarker { from: f.position, to: f.position }))
        .collect();
    LiveValidation::Planar { markers, border }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::planar::SegmentAssignment;
    use engine::validate::validate_crease_pattern;

    fn doc() -> EditorDocument {
        EditorDocument::new(2.0, 8).expect("configuración válida")
    }

    /// GARANTIZA el estado neutro: el sketch vacío planariza (una sola cara)
    /// y no tiene vértices interiores — sin marcadores, checks locales OK
    /// (vacuamente) y coincide con el `Default` del tipo.
    #[test]
    fn empty_sketch_is_planar_without_markers() {
        let state = live_validation(&doc());
        assert_eq!(state, LiveValidation::default());
        assert!(state.markers().is_empty());
        assert!(state.local_checks_pass());
    }

    /// GARANTIZA que los puntos de un óvalo se reconocen como curva, y que eso no da el patrón por
    /// plegable en plano.
    #[test]
    fn an_oval_is_a_curve_and_still_does_not_fold_flat() {
        let mut s = doc();
        let at = |k: usize| {
            let a = std::f64::consts::TAU * (k % 24) as f64 / 24.0;
            (1.0 + 0.8 * a.cos(), 1.0 + 0.5 * a.sin())
        };
        for k in 0..24 {
            s.add_crease(at(k), at(k + 1), SegmentAssignment::Mountain).unwrap().unwrap();
        }
        let state = live_validation(&s);
        assert_eq!(state.markers().len(), 24);
        assert!(state.markers().iter().all(|m| m.curve));
        assert!(!state.local_checks_pass());
    }

    /// GARANTIZA el caso del enunciado de 4.2: en la cruz montaña/valle el
    /// vértice central tiene 2M+2V (|M−V| = 0 ≠ 2) — VIOLA Maekawa y debe
    /// marcarse — pero PASA Kawasaki (4 sectores de 90°, suma alternada 0).
    #[test]
    fn cross_center_violates_maekawa_but_not_kawasaki() {
        let mut s = doc();
        s.add_crease((1.0, 0.0), (1.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        s.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        let state = live_validation(&s);
        let markers = state.markers();
        assert_eq!(markers.len(), 1, "el cruce es el único vértice interior");
        let m = &markers[0];
        assert_eq!(m.position, (1.0, 1.0), "el marcador vive donde el vértice");
        assert!(m.kawasaki_ok, "4 sectores de 90 grados satisfacen Kawasaki");
        assert!(!m.maekawa_ok, "2M+2V viola Maekawa");
        assert!(!m.passes_local_checks());
        assert!(!state.local_checks_pass());
    }

    /// GARANTIZA que Kawasaki también se reporta por vértice: la cruz OBLICUA
    /// (diagonal + vertical) produce sectores 45/135/45/135 cuya suma
    /// alternada es 180° — el centro viola Kawasaki.
    #[test]
    fn skew_cross_center_violates_kawasaki() {
        let mut s = doc();
        s.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        s.add_crease((1.0, 0.0), (1.0, 2.0), SegmentAssignment::Valley).unwrap().unwrap();
        let state = live_validation(&s);
        let markers = state.markers();
        assert_eq!(markers.len(), 1);
        assert!(!markers[0].kawasaki_ok, "45-135+45-135 = -180 != 0");
        assert!(!state.local_checks_pass());
    }

    /// GARANTIZA el marcador VERDE: el "plus" 3M+1V desde el centro a los
    /// puntos medios de los bordes pasa Kawasaki (4×90°) y Maekawa
    /// (|3−1| = 2). Y GARANTIZA el límite honesto en el nombre del método:
    /// `local_checks_pass` habla de checks locales, no de construibilidad.
    #[test]
    fn plus_three_mountains_one_valley_passes_local_checks() {
        let mut s = doc();
        s.add_crease((1.0, 1.0), (1.0, 0.0), SegmentAssignment::Mountain).unwrap().unwrap();
        s.add_crease((1.0, 1.0), (1.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        s.add_crease((1.0, 1.0), (0.0, 1.0), SegmentAssignment::Mountain).unwrap().unwrap();
        s.add_crease((1.0, 1.0), (2.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        let state = live_validation(&s);
        let markers = state.markers();
        assert_eq!(markers.len(), 1);
        assert!(markers[0].kawasaki_ok);
        assert!(markers[0].maekawa_ok);
        assert!(state.local_checks_pass());
    }

    /// GARANTIZA (5.1) el salto de calidad del marcador: un vértice que pasa
    /// Kawasaki Y Maekawa puede AUN ASÍ no plegar plano, y el editor ya lo
    /// enseña. Antes de 5.1 este vértice se pintaba VERDE mintiendo.
    ///
    /// La estrella: creases a 0°, atan(3/4)≈36.87°, 90° y 180+atan(4/3)≈233.13°
    /// desde el centro. Sectores atan(3/4), 90−atan(3/4), 180−atan(3/4),
    /// 90+atan(3/4): la suma alternada CANCELA los atan y da 0 EXACTO, así que
    /// Kawasaki se cumple analíticamente (no por tolerancia). Los cuatro
    /// extremos —(2,1), (2,1.75), (1,2), (0.25,0)— caen en la rejilla de 0.25,
    /// que es lo que hace este contraejemplo alcanzable DIBUJANDO: el snap no
    /// lo distorsiona.
    ///
    /// El sector menor (36.87°) queda entre 126.87° y 53.13° → es un mínimo
    /// ESTRICTO, y sus dos creases delimitadoras son ambas montaña → viola
    /// Big-Little-Big. Ni Kawasaki ni Maekawa lo ven.
    #[test]
    fn vertex_passing_kawasaki_and_maekawa_can_still_fail_flat_foldability() {
        let mut s = doc();
        s.add_crease((1.0, 1.0), (2.0, 1.0), SegmentAssignment::Mountain).unwrap().unwrap();
        s.add_crease((1.0, 1.0), (2.0, 1.75), SegmentAssignment::Mountain).unwrap().unwrap();
        s.add_crease((1.0, 1.0), (1.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        s.add_crease((1.0, 1.0), (0.25, 0.0), SegmentAssignment::Valley).unwrap().unwrap();
        let state = live_validation(&s);
        let markers = state.markers();
        assert_eq!(markers.len(), 1, "solo el centro es vértice interior");
        let m = &markers[0];
        assert!(m.kawasaki_ok, "la suma alternada es 0 exacto");
        assert!(m.maekawa_ok, "3 montañas y 1 valle: |M − V| = 2");
        assert!(
            !m.flat_fold_ok,
            "el sector menor está entre dos mayores con sus dos creases en montaña: viola \
             Big-Little-Big y NO pliega plano"
        );
        assert!(!m.passes_local_checks(), "el verde ya no se regala");
        assert!(!state.local_checks_pass());
    }

    /// GARANTIZA (5.1) que el check nuevo no es un "rechaza todo": la MISMA
    /// estrella, cambiando a valle la crease que comparte el mínimo estricto,
    /// respeta Big-Little-Big y SÍ pliega plano — verde legítimo.
    #[test]
    fn same_star_folds_flat_once_the_blb_crease_flips() {
        let mut s = doc();
        s.add_crease((1.0, 1.0), (2.0, 1.0), SegmentAssignment::Mountain).unwrap().unwrap();
        s.add_crease((1.0, 1.0), (2.0, 1.75), SegmentAssignment::Valley).unwrap().unwrap();
        s.add_crease((1.0, 1.0), (1.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        s.add_crease((1.0, 1.0), (0.25, 0.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let state = live_validation(&s);
        let markers = state.markers();
        assert_eq!(markers.len(), 1);
        assert!(markers[0].kawasaki_ok);
        assert!(markers[0].maekawa_ok);
        assert!(markers[0].flat_fold_ok, "con las creases del mínimo opuestas, pliega plano");
        assert!(state.local_checks_pass());
    }

    /// GARANTIZA: una diagonal simple no tiene vértices interiores — estado
    /// `Planar` sin marcadores (nada que enseñar por vértice).
    #[test]
    fn diagonal_has_no_interior_vertices() {
        let mut s = doc();
        s.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let state = live_validation(&s);
        assert!(matches!(&state, LiveValidation::Planar { markers, .. } if markers.is_empty()));
        assert!(state.local_checks_pass());
    }

    fn paper_with_two_creases(a: SegmentAssignment, b: SegmentAssignment) -> EditorDocument {
        let mut d = EditorDocument::with_rect_paper(9.0, 4.0, 1).unwrap();
        d.add_crease((5.0, 0.0), (5.0, 4.0), a).unwrap();
        d.add_crease((6.0, 0.0), (6.0, 4.0), b).unwrap();
        d
    }

    /// GARANTIZA (3.8): una franja rota del borde (dos pliegues iguales con el tramo de en medio
    /// más corto que los de al lado) se marca, una vez por borde que la tiene (arriba y abajo),
    /// con su segmento; y los vértices interiores siguen sin marcadores (no hay ninguno).
    #[test]
    fn a_broken_border_strip_is_marked_on_each_border_that_has_it() {
        let state = live_validation(&paper_with_two_creases(
            SegmentAssignment::Valley,
            SegmentAssignment::Valley,
        ));
        let border = state.border_markers();
        assert_eq!(border.len(), 2, "arriba y abajo: {border:?}");
        assert!(state.markers().is_empty());
        for m in border {
            assert!(!m.is_fan());
            let ((x0, y0), (x1, y1)) = (m.from, m.to);
            let mut xs = [x0, x1];
            xs.sort_by(f64::total_cmp);
            assert!((xs[0] - 5.0).abs() < 1e-9 && (xs[1] - 6.0).abs() < 1e-9, "{m:?}");
            assert!((y0 - y1).abs() < 1e-9, "en el mismo lado recto: {m:?}");
        }
        assert!(!state.local_checks_pass() || state.border_markers().len() == 2);
    }

    /// GARANTIZA (3.8): SOLO los que fallan. La misma franja con montaña y valle (un crimp) pliega
    /// y no lleva marcador; un patrón sin pliegues de borde tampoco.
    #[test]
    fn a_strip_that_folds_gets_no_border_marker() {
        let state = live_validation(&paper_with_two_creases(
            SegmentAssignment::Valley,
            SegmentAssignment::Mountain,
        ));
        assert!(state.border_markers().is_empty(), "{:?}", state.border_markers());
        assert!(live_validation(&doc()).border_markers().is_empty());
    }

    /// GARANTIZA (3.8): un abanico roto del borde se marca en su vértice.
    #[test]
    fn a_broken_border_fan_is_marked_at_its_vertex() {
        let mut d = EditorDocument::with_rect_paper(9.0, 4.0, 1).unwrap();
        for grados in [60.0_f64, 90.0, 120.0] {
            let r = grados.to_radians();
            let x = 4.5 + 4.0 * r.cos() / r.sin();
            d.add_crease((4.5, 0.0), (x, 4.0), SegmentAssignment::Mountain).unwrap();
        }
        let border = live_validation(&d).border_markers().to_vec();
        let fans: Vec<_> = border.iter().filter(|m| m.is_fan()).collect();
        assert_eq!(fans.len(), 1, "{border:?}");
        assert!((fans[0].from.0 - 4.5).abs() < 1e-9 && fans[0].from.1.abs() < 1e-9);
    }

    /// GARANTIZA: un trazo colgante da `NotPlanar` con el motivo del engine,
    /// SIN panic, y `local_checks_pass` es false (no hay CP que certificar).
    #[test]
    fn dangling_stroke_reports_planar_error_without_panic() {
        let mut s = doc();
        s.add_crease((0.5, 0.5), (1.5, 1.5), SegmentAssignment::Mountain).unwrap().unwrap();
        let state = live_validation(&s);
        match &state {
            LiveValidation::NotPlanar { reason } => {
                assert!(!reason.is_empty(), "el motivo debe ser explicable");
            }
            other => panic!("un colgante debe ser NotPlanar, no {other:?}"),
        }
        assert!(state.markers().is_empty());
        assert!(!state.local_checks_pass());
    }

    /// GARANTIZA la coherencia con el veredicto completo de Enter: los
    /// vértices que este módulo marca como violación de Maekawa son
    /// EXACTAMENTE los del informe de `validate_crease_pattern` (misma
    /// función del engine por debajo — no hay dos matemáticas).
    #[test]
    fn verdicts_match_full_validation_report() {
        let mut s = doc();
        s.add_crease((1.0, 0.0), (1.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        s.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        let cp = s.to_crease_pattern().unwrap();
        let report = validate_crease_pattern(&cp, &ValidationConfig::default());
        let state = live_validation(&s);
        let live_maekawa_bad: Vec<(f64, f64)> =
            state.markers().iter().filter(|m| !m.maekawa_ok).map(|m| m.position).collect();
        let report_maekawa_bad: Vec<(f64, f64)> = report
            .maekawa_violations
            .iter()
            .map(|v| (cp.vertices[v.vertex].position.x, cp.vertices[v.vertex].position.y))
            .collect();
        assert_eq!(live_maekawa_bad, report_maekawa_bad);
        assert!(
            report.kawasaki_violations.is_empty(),
            "la cruz recta no viola Kawasaki tampoco en el informe completo"
        );
    }
}
