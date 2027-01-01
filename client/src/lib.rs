//! Cliente Bevy del visor 3D de crease patterns (Fase 2) y, desde el pivot de
//! Fase 4, del EDITOR MANUAL 2D→3D que es el flujo principal del producto.
//!
//! Arquitectura: la lógica no trivial vive en módulos PUROS testeables sin
//! ventana ni `App` ([`camera_controller`], [`input_map`], [`fold_model`],
//! [`fold_fraction`], [`gizmo_arc`], [`picking`], [`selection`],
//! [`collision_feedback`], [`view_transition`], [`history`],
//! [`candidates`], [`presets`], [`fold_animation`], [`ui_panel`],
//! [`editor`], [`editor_validation`]); los systems de Bevy ([`app`], [`ui`],
//! [`editor_ui`]) son
//! adaptadores finos sobre ellos. El estado de verdad del plegado es
//! `FoldState` + posición fraccional en la trayectoria — nunca los transforms
//! de Bevy — y el undo/redo de 2.7 opera sobre snapshots de ese estado con
//! granularidad de gesto. Los candidatos del ai-service (2.8), las formas
//! predefinidas domo/puente (3.3) y los sketches del editor manual (4.1)
//! pasan OBLIGATORIAMENTE por la validación local del engine antes de poder
//! mostrarse. Desde 4.4 la IA y los presets son asistencia OPCIONAL relegada
//! a un panel de acciones y un overlay de ayuda (tecla `?`): cada botón
//! dispara EXACTAMENTE el mismo camino de código que su atajo (mensaje
//! `ui::UiActionMsg` fundido con la tecla sobre el mismo predicado puro de
//! `input_map`). Desde 6.0 esa UI se pinta con egui (`bevy_egui`, workspace
//! con barra de menú, panel de acciones, barra de estado y ventana de
//! ayuda — ADR-0002); el catálogo sigue siendo puro en [`ui_panel`] y el
//! adaptador es [`ui`]. Desde 4.1 la tecla `E` alterna el MODO EDITOR: dibujo de
//! trazos montaña/valle sobre el papel con rejilla de snap, historial propio
//! ([`History<EditorSketch>`](history::History), separado del de plegado —
//! decisión documentada en [`editor`]) y "Construir 3D" (Enter) que delega la
//! geometría en `engine::planar` y el veredicto en `validate_crease_pattern`.

#[cfg(not(target_arch = "wasm32"))]
pub mod agents;
pub mod app;
pub mod app_screen;
pub mod appearance;
pub mod appearance_render;
pub mod build_task;
pub mod camera_controller;
pub mod candidates;
#[cfg(not(target_arch = "wasm32"))]
pub mod chat;
pub mod collision_feedback;
pub mod confirm;
pub mod crease_link;
pub mod curve_ui;
pub mod drag;
pub mod editor;
pub mod editor_panels;
pub mod editor_ui;
pub mod editor_validation;
pub mod editor_view;
pub mod elastic_notice;
#[cfg(not(target_arch = "wasm32"))]
pub mod file_drop;
pub mod file_io;
pub mod final_figure;
pub mod final_figure_ui;
#[cfg(target_arch = "wasm32")]
pub mod final_figure_web;
pub mod fold_animation;
pub mod fold_diagnosis;
pub mod fold_fraction;
pub mod fold_model;
pub mod fold_view;
#[cfg(not(target_arch = "wasm32"))]
pub mod folder_settings;
pub mod generators_ui;
pub mod gizmo_arc;
pub mod history;
pub mod icons;
pub mod import_alert;
pub mod input_gate;
pub mod input_map;
pub mod keyboard;
#[cfg(not(target_arch = "wasm32"))]
pub mod launch_args;
pub mod layer_shading;
pub mod layer_steps;
pub mod layers_job;
pub mod legacy_autosave;
#[cfg(not(target_arch = "wasm32"))]
pub mod linux_integration;
#[cfg(not(target_arch = "wasm32"))]
pub mod logging;
pub mod mv_assign_ui;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod native_responsiveness;
#[cfg(test)]
mod packaging_guards;
pub mod paper_grab;
pub mod paper_grain;
pub mod pattern_lines;
pub mod physics_pacing;
pub mod picking;
pub mod presets;
pub mod project_session;
pub mod project_store;
#[cfg(not(target_arch = "wasm32"))]
pub mod projects_startup;
pub mod projects_ui;
pub mod projects_view;
pub mod read_only;
pub mod reconstruct_ui;
pub mod refinement_policy;
pub mod rename;
pub mod report;
pub mod round_ui;
pub mod selection;
pub mod settings;
pub mod shape_ui;
#[cfg(test)]
mod text_guards;
pub mod theme;
pub mod toasts;
pub mod tool_palette;
#[cfg(not(target_arch = "wasm32"))]
pub mod track_disk_cache;
pub mod track_layers;
pub mod track_stages;
pub mod track_systems;
pub mod track_view;
pub mod tree_design;
pub mod tree_picture;
pub mod tree_view;
pub mod two_sides;
pub mod ui;
pub mod ui_panel;
#[cfg(not(target_arch = "wasm32"))]
pub mod update_check;
pub mod view_transition;
pub mod web_crash;
pub mod web_durability;
pub mod web_import;
#[cfg(target_arch = "wasm32")]
pub mod web_startup;
pub mod web_storage;
pub mod web_tabs;
#[cfg(not(target_arch = "wasm32"))]
pub mod window_icon;
pub mod worker_slot;
