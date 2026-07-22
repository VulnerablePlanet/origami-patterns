# ADR-0002 — Stack de UI del editor profesional: Bevy 0.18 + bevy_egui

- **Estado:** aceptada (2026-07-21, decisión del usuario en la planificación
  de Fase 6).
- **Contexto:** la investigación técnica
  (`research/Next-Generation Computational Origami Platform – Research
  Study.md`, §4 y §7) recomienda **egui** para la GUI del CAD y sugiere
  render sobre **wgpu crudo**, observando que "Bevy puede ser overkill (ECS
  overhead)". El sistema existente es un cliente Bevy 0.18 (~8.300 líneas)
  con visor 3D, picking propio, gizmos, transición 2D↔3D y editor 2D mínimo,
  todo validado por tests y desplegable a WASM.

## Decisión

Mantener Bevy como runtime/render y adoptar egui vía **`bevy_egui` 0.39**
(única serie compatible con Bevy 0.18 según la tabla oficial del proyecto;
soporta nativo y wasm32/webgl2). Los paneles, menús, inspector, barra de
estado y diálogos del editor profesional se construyen en egui; los
viewports (escena 3D y lienzo 2D del editor) siguen siendo Bevy.

## Justificación

1. **La recomendación operativa de la investigación es egui, no "no-Bevy".**
   El valor de UX (inmediate-mode, widgets CAD, docking, integración wgpu)
   está en egui; el argumento contra Bevy es de peso del runtime, y aquí el
   runtime YA está pagado y validado (Fases 2–5.8).
2. **Reescribir a wgpu crudo descartaría el visor completo** (cámara, picking
   Möller–Trumbore, gizmo de bisagra, drag proyectado a la variedad válida,
   transición de vista) sin ganancia funcional medible para el editor.
3. **Riesgo acotado y verificado:** bevy_egui 0.39 existe exactamente para
   Bevy 0.18, corre en WASM y convive con `bevy_pbr`/`bevy_gizmos`.

## Consecuencias

- Los systems de UI corren en el schedule `EguiPrimaryContextPass`
  (multipass) de bevy_egui; los mensajes `UiActionMsg` emitidos por botones
  pueden consumirse en el `Update` siguiente (≤1 frame, imperceptible). El
  teclado sigue siendo mismo-frame.
- El predicado "puntero sobre UI" pasa de consultar nodos `bevy_ui`
  (`pointer_over_ui`) al recurso `UiHoverRes` publicado por el pass de egui
  (`Context::is_pointer_over_area` + `wants_pointer_input`).
- Se retiran las features `bevy_ui_render` y `default_font` de Bevy: nada
  fuera del panel migrado usaba `bevy_ui`. egui trae su propia fuente con
  cobertura Unicode (la restricción histórica de etiquetas ASCII deja de ser
  técnica; se conserva por ahora para no batir el catálogo).
- El contrato de 4.4 ("un solo camino de código por acción") se mantiene
  textualmente: el catálogo `ui_panel.rs` sigue puro y los systems de `app`
  siguen fundiendo tecla O botón sobre los mismos predicados de `input_map`.
