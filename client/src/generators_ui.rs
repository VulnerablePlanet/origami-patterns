//! Diálogos de los GENERADORES paramétricos (Fase 6.8): menú «Insertar →
//! Generador», ventanas egui con parámetros y ejecución.
//!
//! Adaptador FINO sobre `editor_core::generators` (puro): la ventana recoge
//! parámetros y, al pulsar «Generar», deja la petición pendiente; el system
//! [`handle_generator`] (Update) la ejecuta y ADOPTA el documento resultante
//! reusando `file_io::adopt_document` — mismo camino que abrir un proyecto
//! (resetea historial, selección y vista). Los límites del engine llegan como
//! error del generador y se muestran en la propia ventana (nunca un panic).

use bevy::prelude::*;
use bevy_egui::egui;

use crate::editor_ui::{
    EditorDocumentRes, EditorFeedbackRes, EditorHistoryRes, EditorSelectionRes, EditorViewRes,
};
use editor_core::generators;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeneratorKind {
    Miura,
    Accordion,
    TreeStar,
    /// Diseño de Lang COMPLETO: el empaquetado busca dónde van las puntas
    /// (`engine::design`), en vez de usar el polígono regular escrito a mano.
    TreeDesign,
    Waterbomb,
    /// Pliegues iguales desde el centro, en papel redondo.
    RadialStar,
    /// Polígono que gira al plegarse, en papel redondo.
    RoundTwist,
}

impl GeneratorKind {
    fn title(self) -> &'static str {
        match self {
            GeneratorKind::Miura => "Generar Miura",
            GeneratorKind::Accordion => "Generar acordeón (box-pleating)",
            GeneratorKind::TreeStar => "Generar TreeMaker (estrella)",
            GeneratorKind::TreeDesign => "Disenar por empaquetado (arbol -> patron)",
            GeneratorKind::Waterbomb => "Generar waterbomb",
            GeneratorKind::RadialStar => "Generar estrella radial (papel redondo)",
            GeneratorKind::RoundTwist => "Generar giro (papel redondo)",
        }
    }
}

/// Parámetros de TODOS los generadores (unión: la ventana usa los del generador
/// abierto). Nacen con valores sensatos y válidos.
#[derive(Debug, Clone, Copy)]
pub struct GenParams {
    pub miura_cols: usize,
    pub miura_rows: usize,
    pub beta_base: f64,
    pub rho_drive: f64,
    pub scale: f64,
    pub acc_panels: usize,
    pub acc_width: u32,
    pub acc_height: u32,
    pub acc_pitch: f64,
    pub star_legs: usize,
    pub star_len: f64,
    /// Lado del papel para el diseño por empaquetado.
    pub design_paper: f64,
    pub wb_cells: usize,
    pub wb_cell: f64,
    pub radial_creases: u32,
    pub twist_sides: u32,
    /// Radio del polígono respecto al del papel.
    pub twist_size: f64,
    pub twist_turn: f64,
    pub diameter: f64,
}

impl Default for GenParams {
    fn default() -> Self {
        GenParams {
            miura_cols: 3,
            miura_rows: 2,
            beta_base: 1.2,
            rho_drive: 0.8,
            scale: 1.0,
            acc_panels: 4,
            acc_width: 1,
            acc_height: 2,
            acc_pitch: 0.5,
            star_legs: 4,
            design_paper: 2.0,
            star_len: 1.0,
            wb_cells: 3,
            wb_cell: 0.7,
            radial_creases: 16,
            twist_sides: 6,
            twist_size: 0.3,
            twist_turn: 30.0,
            diameter: 2.0,
        }
    }
}

/// Estado del diálogo de generadores.
#[derive(Resource, Default)]
pub struct EditorGeneratorRes {
    /// Generador cuyo diálogo está abierto (`None` = ninguno).
    pub open: Option<GeneratorKind>,
    pub params: GenParams,
    /// El usuario pulsó «Generar»: [`handle_generator`] lo ejecuta en Update.
    pub request: bool,
    /// Último mensaje (error del generador) para mostrar en la ventana.
    pub status: String,
}

/// Añade el menú «Insertar» a la barra (llamado desde `ui::menu_bar`).
pub fn insert_menu(ui: &mut egui::Ui, generator: &mut EditorGeneratorRes) {
    ui.menu_button("Insertar", |ui| {
        let mut item = |ui: &mut egui::Ui, label: &str, kind: GeneratorKind| {
            if ui.button(label).clicked() {
                generator.open = Some(kind);
                generator.status.clear();
                ui.close();
            }
        };
        item(ui, "Miura…", GeneratorKind::Miura);
        item(ui, "Acordeón (box-pleating)…", GeneratorKind::Accordion);
        item(ui, "TreeMaker (estrella)…", GeneratorKind::TreeStar);
        item(ui, "Disenar por empaquetado…", GeneratorKind::TreeDesign);
        item(ui, "Waterbomb…", GeneratorKind::Waterbomb);
        ui.separator();
        item(ui, "Estrella radial (papel redondo)…", GeneratorKind::RadialStar);
        item(ui, "Giro (papel redondo)…", GeneratorKind::RoundTwist);
    });
}

/// Dibuja la ventana del generador abierto (llamado desde `ui::workspace_ui`).
pub fn generator_dialog(ctx: &egui::Context, generator: &mut EditorGeneratorRes) {
    let Some(kind) = generator.open else {
        return;
    };
    let mut open = true;
    egui::Window::new(kind.title()).open(&mut open).resizable(false).collapsible(false).show(
        ctx,
        |ui| {
            let p = &mut generator.params;
            match kind {
                GeneratorKind::Miura => {
                    grid_row(ui, "Columnas", &mut p.miura_cols, 2, 4);
                    grid_row(ui, "Filas", &mut p.miura_rows, 2, 4);
                    ui.horizontal(|ui| {
                        ui.label("β base");
                        ui.add(
                            egui::DragValue::new(&mut p.beta_base).speed(0.01).range(1.05..=1.48),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("ρ conductor");
                        ui.add(
                            egui::DragValue::new(&mut p.rho_drive).speed(0.01).range(0.35..=1.30),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Escala");
                        ui.add(egui::DragValue::new(&mut p.scale).speed(0.01).range(0.6..=1.8));
                    });
                }
                GeneratorKind::Accordion => {
                    ugrid_row(ui, "Paneles", &mut p.acc_panels, 1, 32);
                    u32_row(ui, "Ancho de panel", &mut p.acc_width, 1, 16);
                    u32_row(ui, "Altura", &mut p.acc_height, 1, 16);
                    ui.horizontal(|ui| {
                        ui.label("Paso");
                        ui.add(
                            egui::DragValue::new(&mut p.acc_pitch).speed(0.01).range(0.05..=2.0),
                        );
                    });
                }
                GeneratorKind::TreeStar => {
                    ugrid_row(ui, "Radios", &mut p.star_legs, 3, 8);
                    ui.horizontal(|ui| {
                        ui.label("Longitud de radio");
                        ui.add(egui::DragValue::new(&mut p.star_len).speed(0.01).range(0.2..=4.0));
                    });
                }
                GeneratorKind::TreeDesign => {
                    ugrid_row(ui, "Puntas", &mut p.star_legs, 3, 8);
                    ui.horizontal(|ui| {
                        ui.label("Longitud de punta");
                        ui.add(egui::DragValue::new(&mut p.star_len).speed(0.01).range(0.1..=2.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Papel");
                        ui.add(
                            egui::DragValue::new(&mut p.design_paper).speed(0.05).range(1.0..=8.0),
                        );
                    });
                    ui.weak("El empaquetado busca donde van las puntas.");
                    ui.weak("La escala resultante es una COTA INFERIOR del optimo.");
                    // La frontera real, MEDIDA (engine/tests/design_coverage_test).
                    ui.colored_label(
                        crate::theme::of(ui.ctx()).warning,
                        "Por este camino solo sale adelante la de 4 puntas.",
                    );
                    ui.weak("Para las demas figuras usa la pestaña Árbol.");
                }
                GeneratorKind::Waterbomb => {
                    ugrid_row(ui, "Celdas por lado", &mut p.wb_cells, 1, 12);
                    ui.horizontal(|ui| {
                        ui.label("Tamaño de celda");
                        ui.add(egui::DragValue::new(&mut p.wb_cell).speed(0.01).range(0.1..=2.0));
                    });
                }
                GeneratorKind::RadialStar => {
                    ui.horizontal(|ui| {
                        ui.label("Pliegues");
                        // De dos en dos: con un número impar no se puede aplanar.
                        let mut pairs = p.radial_creases / 2;
                        ui.add(
                            egui::DragValue::new(&mut pairs)
                                .range(2..=32)
                                .custom_formatter(|n, _| (2.0 * n).to_string())
                                .custom_parser(|s| s.trim().parse::<f64>().ok().map(|n| n / 2.0)),
                        );
                        p.radial_creases = 2 * pairs;
                    });
                    diameter_row(ui, &mut p.diameter);
                }
                GeneratorKind::RoundTwist => {
                    u32_row(ui, "Lados", &mut p.twist_sides, 3, 12);
                    ui.horizontal(|ui| {
                        ui.label("Tamaño del centro");
                        ui.add(
                            egui::DragValue::new(&mut p.twist_size).speed(0.01).range(0.05..=0.5),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Giro");
                        let most = generators::max_twist_turn(p.twist_sides);
                        ui.add(
                            egui::DragValue::new(&mut p.twist_turn)
                                .speed(0.5)
                                .range(10.0..=most)
                                .suffix("°"),
                        );
                    });
                    diameter_row(ui, &mut p.diameter);
                }
            }
            ui.separator();
            ui.label("Reemplaza el documento actual por el patrón generado (editable).");
            if ui.button("Generar").clicked() {
                generator.request = true;
            }
            if !generator.status.is_empty() {
                ui.separator();
                ui.colored_label(crate::theme::of(ui.ctx()).warning, &generator.status);
            }
        },
    );
    if !open {
        generator.open = None;
        generator.status.clear();
    }
}

fn diameter_row(ui: &mut egui::Ui, diameter: &mut f64) {
    ui.horizontal(|ui| {
        ui.label("Diámetro");
        ui.add(egui::DragValue::new(diameter).speed(0.05).range(0.5..=8.0));
    });
}

fn grid_row(ui: &mut egui::Ui, label: &str, value: &mut usize, lo: usize, hi: usize) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).range(lo..=hi));
    });
}

fn ugrid_row(ui: &mut egui::Ui, label: &str, value: &mut usize, lo: usize, hi: usize) {
    grid_row(ui, label, value, lo, hi);
}

fn u32_row(ui: &mut egui::Ui, label: &str, value: &mut u32, lo: u32, hi: u32) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).range(lo..=hi));
    });
}

/// Ejecuta la generación pendiente (Update) y ADOPTA el documento resultante,
/// o deja el error en la ventana. Mismo camino de adopción que abrir proyecto.
#[allow(clippy::too_many_arguments)]
pub fn handle_generator(
    mut generator: ResMut<EditorGeneratorRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut selection: ResMut<EditorSelectionRes>,
    mut view: ResMut<EditorViewRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
) {
    if !generator.request {
        return;
    }
    generator.request = false;
    let Some(kind) = generator.open else {
        return;
    };
    let p = generator.params;
    let result = match kind {
        GeneratorKind::Miura => {
            generators::miura(p.miura_cols, p.miura_rows, p.beta_base, p.rho_drive, p.scale)
        }
        GeneratorKind::Accordion => {
            generators::accordion(p.acc_panels, p.acc_width, p.acc_height, p.acc_pitch)
        }
        GeneratorKind::TreeStar => generators::tree_star(p.star_legs, p.star_len),
        GeneratorKind::TreeDesign => {
            generators::tree_design(p.star_legs, p.star_len, p.design_paper)
        }
        GeneratorKind::Waterbomb => generators::waterbomb(p.wb_cells, p.wb_cell),
        GeneratorKind::RadialStar => generators::radial_star(p.radial_creases, p.diameter),
        GeneratorKind::RoundTwist => {
            generators::round_twist(p.twist_sides, p.twist_size, p.twist_turn, p.diameter)
        }
    };
    match result {
        Ok(mut doc) => {
            // Cambian los pliegues, no la figura: el árbol del proyecto se queda.
            doc.set_tree(document.0.tree().clone());
            crate::file_io::adopt_document(
                doc,
                None,
                &mut document,
                &mut history,
                &mut selection,
                &mut view,
                &mut feedback,
            );
            generator.status.clear();
            generator.open = None;
        }
        Err(e) => {
            generator.status = format!("{e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_redondos_por_defecto_salen_a_la_primera() {
        let p = GenParams::default();
        assert!(generators::radial_star(p.radial_creases, p.diameter).is_ok());
        assert!(
            generators::round_twist(p.twist_sides, p.twist_size, p.twist_turn, p.diameter).is_ok()
        );
    }

    /// 11.0c: el Miura que el diálogo genera con sus valores POR DEFECTO (β 1,2) pliega: ningún
    /// vértice roto. Antes el generador calculaba mal la fase de las filas con β > ~1,107 y el
    /// patrón que recibía el usuario al pulsar «Generar» sin tocar nada no plegaba.
    #[test]
    fn el_miura_por_defecto_del_dialogo_pliega() {
        let p = GenParams::default();
        let cp = generators::miura(p.miura_cols, p.miura_rows, p.beta_base, p.rho_drive, p.scale)
            .expect("los valores por defecto son válidos")
            .to_crease_pattern()
            .expect("planariza");
        let d = engine::flat_diagnosis::diagnose_flat(&cp, &Default::default());
        assert!(d.issues.is_empty(), "β {}: {:?}", p.beta_base, d.issues);
    }
}
