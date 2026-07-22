//! Formas predefinidas domo/puente (Fase 3.3): vectores de parámetros de la
//! gramática `data::grammar` CURADOS a mano, cargados vía el mismo camino de
//! "documento nuevo" que los candidatos del ai-service (2.8):
//! `GrammarParams::from_vector` → `expand` → `validate_crease_pattern`
//! OBLIGATORIA. Solo un CP con `report.is_valid == true` debe llegar a
//! `FoldModel::from_cp` (ver `app.rs`).
//!
//! HONESTIDAD (crítico, ver el plan): estos NO son aproximaciones geométricas
//! de un domo o un puente reales — son teselaciones Miura-ori 1-GDL CURADAS y
//! etiquetadas "domo"/"puente" porque su geometría PLEGADA medida es
//! genuinamente distinta (huella alargada vs. compacta, ambas con altura Z no
//! trivial). El diseño inverso genérico (parametrizar la gramática para
//! encajar una superficie objetivo) está FUERA de alcance de esta fase.
//!
//! Los dos vectores de abajo se derivaron EMPÍRICAMENTE con la utilidad de
//! exploración `client/examples/explore_presets.rs`
//! (`cargo run -p client --example explore_presets`): para cada candidato se
//! midió la caja envolvente 3D del FRAME FINAL de `bar_hinge_solve` (el
//! plegado objetivo). Los números medidos de los dos elegidos están
//! documentados junto a cada variante.

use data::grammar::GrammarParams;
use engine::cp::CreasePattern;
use engine::validate::{validate_crease_pattern, ValidationConfig, ValidationReport};

/// Forma predefinida seleccionable (teclas 1/2 en `app.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PredefinedShape {
    Dome,
    Bridge,
}

impl PredefinedShape {
    /// Slug estable (logs, posible serialización futura).
    pub fn name(&self) -> &'static str {
        match self {
            PredefinedShape::Dome => "dome",
            PredefinedShape::Bridge => "bridge",
        }
    }

    /// Nombre para mostrar en la UI.
    pub fn display_name(&self) -> &'static str {
        match self {
            PredefinedShape::Dome => "Domo",
            PredefinedShape::Bridge => "Puente",
        }
    }

    /// Vector de parámetros curado de `data::grammar` (dimensión
    /// `data::grammar::PARAM_DIM`).
    ///
    /// # Geometría plegada MEDIDA (frame final de `bar_hinge_solve`, ver
    /// `explore_presets.rs`)
    ///
    /// IMPORTANTE (descubrimiento de la exploración): una grilla DENSA (≥ 3
    /// columnas Y ≥ 3 filas de paneles interiores, p. ej. 3×3) fue
    /// SISTEMÁTICAMENTE inválida (`rigid_foldability: Failed`) — coherente
    /// con la advertencia de `GrammarParams::sample` de que las mallas 2D
    /// densas son "casi siempre inválidas por los límites del detector de
    /// 1-GDL". Ambos presets son por tanto TIRAS (`sample` las llama así:
    /// una única fila o columna de vértices interiores), que es la única
    /// región fiablemente 1-GDL de la gramática.
    ///
    /// - **Puente** (grilla 4×2: tira larga de 4 columnas × 1 fila de
    ///   vértices interiores, `beta_slope = 0`, `width_ratio` en su máximo
    ///   1.5): extensión (x, y, z) = **(6.992, 2.441, 1.621)** — ratio de
    ///   huella horizontal x/y ≈ **2.86** (CLARAMENTE alargada en un eje) y
    ///   altura z no trivial (1.621).
    /// - **Domo** (grilla 2×2: el mínimo de la gramática, UN solo vértice
    ///   interior, `beta_slope = 0.03 ≠ 0` para curvatura lateral, `rho_drive`
    ///   alto para más profundidad de cuenco): extensión (x, y, z) =
    ///   **(1.896, 2.090, 1.254)** — ratio de huella horizontal x/y ≈
    ///   **1.10** (huella CUADRADA/compacta) con altura z no trivial (1.254).
    ///
    /// Diferencia de ratio de huella puente−domo ≈ 1.76 (holgada frente al
    /// umbral de distinción de los tests, ver más abajo). Ambas pasan
    /// `validate_crease_pattern` (Kawasaki, 1-GDL, cierre de lazos, sin
    /// colisiones) y ambas tienen z no trivial: son genuinamente 3D, no
    /// aproximaciones planas disfrazadas.
    pub fn params(&self) -> [f64; 8] {
        match self {
            // n_cols=4, n_rows=2 (tira de 4 columnas interiores), beta_base
            // alto + rho_drive bajo (pliegue somero) + width_ratio máximo
            // (1.5): maximiza la elongación horizontal sin aplastar la altura.
            PredefinedShape::Bridge => {
                GrammarParams {
                    n_cols_faces: 4,
                    n_rows_faces: 2,
                    beta_base: 1.45,
                    beta_slope: 0.0,
                    rho_drive: 0.45,
                    scale: 1.2,
                    width_ratio: 1.5,
                    drive_sign: 1.0,
                }
                .to_vector()
                .try_into()
                .expect("to_vector produce PARAM_DIM elementos")
            }
            // n_cols=2, n_rows=2 (grilla mínima: un único vértice interior,
            // así que ni tira ni malla densa entran en conflicto), beta_slope
            // no nulo para curvatura lateral y rho_drive alto para
            // profundidad de cuenco.
            PredefinedShape::Dome => {
                GrammarParams {
                    n_cols_faces: 2,
                    n_rows_faces: 2,
                    beta_base: 1.2,
                    beta_slope: 0.03,
                    rho_drive: 1.1,
                    scale: 1.0,
                    width_ratio: 1.0,
                    drive_sign: 1.0,
                }
                .to_vector()
                .try_into()
                .expect("to_vector produce PARAM_DIM elementos")
            }
        }
    }
}

/// CP + informe de validación de una forma predefinida cargada. El informe se
/// expone completo (como en `/data`, útil para depurar si algún día cambian
/// los vectores curados); el único contrato que `app.rs` puede asumir es
/// `report.is_valid` — nunca se debe mostrar un documento con `is_valid ==
/// false`.
pub struct PresetDocument {
    pub cp: CreasePattern,
    pub report: ValidationReport,
}

/// Carga una forma predefinida: `GrammarParams::from_vector` → `expand` →
/// validación local OBLIGATORIA (misma puerta que los candidatos del
/// ai-service, 2.8). Los vectores de [`PredefinedShape::params`] son curados
/// y ESTÁN garantizados válidos por los tests de este módulo; si algún día se
/// cambian y dejan de validar, el bug está en el vector, no aquí.
pub fn load_preset(shape: PredefinedShape) -> PresetDocument {
    let vector = shape.params();
    let params = GrammarParams::from_vector(&vector)
        .expect("PARAM_DIM fijo: from_vector no falla con un vector de 8 elementos");
    let cp = data::grammar::expand(&params)
        .expect("vector curado: geometría no degenerada (escala/ancho positivos, grilla no vacía)");
    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    PresetDocument { cp, report }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig};
    use engine::fold_state::FoldState;
    use engine::projection::loop_residual;

    /// Caja envolvente 3D (extensión x, y, z) de un conjunto de posiciones.
    fn extent(positions: &[nalgebra::Point3<f64>]) -> [f64; 3] {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in positions {
            for (i, v) in [p.x, p.y, p.z].into_iter().enumerate() {
                min[i] = min[i].min(v);
                max[i] = max[i].max(v);
            }
        }
        [max[0] - min[0], max[1] - min[1], max[2] - min[2]]
    }

    /// GARANTIZA (6.1) la promesa del importador: los DOS presets se abren
    /// como documentos EDITABLES (`editor_core::import`) — su contorno Miura
    /// en zigzag importa como papel POLIGONAL — y la reconstrucción
    /// (documento → planarize_with_border → validate_crease_pattern) vuelve
    /// a ser un patrón VÁLIDO. Nota del límite documentado en el importador:
    /// los target_fold_angle analíticos del preset se descartan y el build
    /// los re-deriva de la asignación; que la validación pase certifica que
    /// esa re-derivación basta para estos patrones.
    #[test]
    fn presets_import_as_editable_documents_and_rebuild_valid() {
        for shape in [PredefinedShape::Dome, PredefinedShape::Bridge] {
            let preset = load_preset(shape);
            let doc = editor_core::import::document_from_crease_pattern(&preset.cp, 8)
                .expect("el preset debe importar como documento editable");
            assert!(
                matches!(doc.paper(), editor_core::document::Paper::Polygon { .. }),
                "el contorno zigzag del Miura es papel poligonal, no cuadrado"
            );
            let rebuilt = doc.to_crease_pattern().expect("el documento debe reconstruir");
            let report = validate_crease_pattern(&rebuilt, &ValidationConfig::default());
            assert!(
                report.is_valid,
                "la reconstrucción del preset {shape:?} debe validar: {report:?}"
            );
        }
    }

    /// GARANTIZA: los DOS presets pasan la validación local OBLIGATORIA (regla
    /// central de 2.8, aplicada aquí a formas curadas en vez de a un fixture
    /// del VAE) — si un vector curado dejara de validar, este test lo detecta.
    #[test]
    fn both_presets_pass_validation() {
        for shape in [PredefinedShape::Dome, PredefinedShape::Bridge] {
            let doc = load_preset(shape);
            assert!(
                doc.report.is_valid,
                "{} debe validar: {:?}",
                shape.display_name(),
                doc.report
            );
        }
    }

    /// GARANTIZA: `params()` hace roundtrip por `GrammarParams::from_vector`
    /// SIN perder la estructura discreta/continua (mismos `n_cols_faces` /
    /// `n_rows_faces`, mismos continuos dentro de epsilon).
    #[test]
    fn params_roundtrip_through_grammar_params() {
        let bridge = GrammarParams::from_vector(&PredefinedShape::Bridge.params()).unwrap();
        assert_eq!(bridge.n_cols_faces, 4);
        assert_eq!(bridge.n_rows_faces, 2);
        assert!((bridge.beta_slope - 0.0).abs() < 1e-9, "puente sin curvatura lateral");

        let dome = GrammarParams::from_vector(&PredefinedShape::Dome.params()).unwrap();
        assert_eq!(dome.n_cols_faces, 2);
        assert_eq!(dome.n_rows_faces, 2);
        assert!(dome.beta_slope.abs() > 1e-9, "domo con curvatura lateral");
    }

    /// GARANTIZA (criterio central de la tarea): las geometrías PLEGADAS del
    /// domo y el puente son MEDIBLEMENTE distintas — el puente tiene una
    /// huella horizontal (x/y) claramente alargada (ratio de aspecto alto),
    /// el domo una huella mucho más compacta/cuadrada (ratio cercano a 1), y
    /// AMBOS tienen altura z no trivial (son genuinamente 3D, no aproximan un
    /// plegado plano). Certificado con el frame FINAL de la trayectoria.
    #[test]
    fn dome_and_bridge_have_measurably_distinct_folded_geometry() {
        let bridge_doc = load_preset(PredefinedShape::Bridge);
        let dome_doc = load_preset(PredefinedShape::Dome);

        let bridge_traj = bar_hinge_solve(&bridge_doc.cp, &BarHingeConfig::default())
            .expect("el puente debe resolver su trayectoria de plegado");
        let dome_traj = bar_hinge_solve(&dome_doc.cp, &BarHingeConfig::default())
            .expect("el domo debe resolver su trayectoria de plegado");

        let bridge_final = &bridge_traj.frames.last().unwrap().positions;
        let dome_final = &dome_traj.frames.last().unwrap().positions;

        let bridge_extent = extent(bridge_final);
        let dome_extent = extent(dome_final);

        let bridge_footprint_aspect =
            bridge_extent[0].max(bridge_extent[1]) / bridge_extent[0].min(bridge_extent[1]);
        let dome_footprint_aspect =
            dome_extent[0].max(dome_extent[1]) / dome_extent[0].min(dome_extent[1]);

        assert!(
            bridge_footprint_aspect > 1.5,
            "el puente debe tener una huella alargada: ratio {bridge_footprint_aspect:.3}"
        );
        assert!(
            dome_footprint_aspect < 1.2,
            "el domo debe tener una huella compacta/cuadrada: ratio {dome_footprint_aspect:.3}"
        );
        assert!(
            bridge_footprint_aspect - dome_footprint_aspect > 0.5,
            "los ratios de huella deben ser CLARAMENTE distintos: puente {bridge_footprint_aspect:.3} \
             vs domo {dome_footprint_aspect:.3}"
        );

        // Ambas formas son genuinamente 3D: altura z no trivial respecto a su
        // huella (no un plegado casi plano).
        assert!(bridge_extent[2] > 0.3, "el puente debe tener altura z no trivial: {bridge_extent:?}");
        assert!(dome_extent[2] > 0.3, "el domo debe tener altura z no trivial: {dome_extent:?}");
    }

    /// GARANTIZA (Fase 3.0): el frame FINAL de cada preset cierra los lazos
    /// con el residuo certificado directamente por el engine (`loop_residual`
    /// ≤ 1e-9), sin depender de un rechazo de `project_to_valid_configuration`
    /// para medirlo.
    #[test]
    fn final_frame_closes_loops_within_tolerance() {
        for shape in [PredefinedShape::Dome, PredefinedShape::Bridge] {
            let doc = load_preset(shape);
            let trajectory = bar_hinge_solve(&doc.cp, &BarHingeConfig::default())
                .expect("preset validado debe resolver trayectoria");
            let final_state: &FoldState = &trajectory.frames.last().unwrap().state;
            let residual = loop_residual(&doc.cp, final_state);
            assert!(
                residual <= 1e-9,
                "{} no cierra lazos en el frame final: residuo {residual:.3e}",
                shape.display_name()
            );
        }
    }
}
