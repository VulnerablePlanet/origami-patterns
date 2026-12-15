# Propuesta: mejorar la usabilidad antes de la v0.2.0

## Intención

La QA web (2026-12-09) halló 20 defectos que rompen o confunden el uso: lienzo fijo, atajos bloqueados, paneles que crecen, jerga y avisos de otro modelo. Arreglarlos antes de la v0.2.0.

## Alcance

### Dentro (lotes A–D, decisiones del usuario del 2026-12-10)
- **A**: #1 `fit_canvas_to_parent`; #5 PDF en bytes Latin-1 (sin `from_utf8_lossy`); #3 deshacer reencuadra si cambia el papel; #2 sin foco automático en el título (se renombra con clic); #18 indicador de guardado de ancho fijo; #17 un solo aviso de almacenamiento.
- **B**: #7+#8 panel izquierdo con `ScrollArea` y ancho acotado; #4 ayuda como `Grid` con acentos, sin la línea Shift+T duplicada y con PDF; #9 mensaje de import que caduca.
- **C**: #10 copy sin jerga ni minúscula tras punto; #14 `EditNote` separado de `Rejected` (sin teñir el botón 3D); #15 `ImportAlert` para SVG vectorizado; #6 el panel «Plegado» describe el modelo mostrado; #12 «Ir al editor» limpio + **«Simular en 3D» sin asignación avisa AL INSTANTE, sin física**.
- **D**: #13 cruz de foco distinguible; #11 lista 3D agrupada y resalte solo del enfocado; #20 ocultar marcas; #16 miniatura tras «Reanudar».

### Fuera
- #19 restaurar propuestas al deshacer.
- Etapas 3D aproximadas / «etapa ›» (cambio futuro «secuencia de plegado 3D»).
- 3D sin papel tras fallo rígido.

## Capacidades

### Nuevas
- `editor-layout`: lienzo web, panel izquierdo, barra superior, ayuda, foco del título, vista tras deshacer.
- `user-feedback-messages`: copy, barra de estado, avisos de edición vs. construcción, aviso de almacenamiento.
- `fold-feedback`: panel «Plegado», pre-chequeo sin asignación, «Ir al editor», marcadores (agrupar, resaltar, ocultar, cruz).
- `pdf-export`: codificación Latin-1 del texto.

### Modificadas
- `project-store`: miniatura regenerada al reanudar un borrador.
- `pattern-import`: el SVG vectorizado abre alerta accionable.

## Enfoque

Opciones recomendadas en `exploration.md`. El pre-chequeo reutiliza `doc_looks_unassigned`. `engine` NO se toca; el cliente no reimplementa matemática de plegado.

## Áreas afectadas

| Crate | Impacto |
|---|---|
| `client` | UI del editor, panel 3D, import, proyectos, almacenamiento web |
| `formats` | `pdf.rs`, `svg_import.rs` |
| `engine`, `editor-core`, `data`, `persistence`, `ai-service` | Ninguno |

## Riesgos

| Riesgo | Prob. | Mitigación |
|---|---|---|
| Pre-chequeo bloquea un CP legítimo | Media | Mismo criterio que el panel 3D; tarea aislada y revisable |
| #6 oculta el panel en casos válidos | Media | Verificar caminos; fallback `ModelSource` |
| Tests de cadenas/ASCII/PDF reescritos | Alta | Sustituir por invariantes (sin duplicados, bytes 0xB7) |

## Plan de reversión

Un commit por hallazgo → `git revert` selectivo; el pre-chequeo (#12) en commit propio. Sin migraciones ni cambios de formato.

## Dependencias

- Base staging c591930; convive con `interpretar-y-asignar-pliegues` (`doc_looks_unassigned`).

## Criterios de éxito

- [ ] Cada hallazgo con test RED→GREEN (`cargo test -p client` / `-p formats`).
- [ ] «Simular en 3D» sin asignación muestra el aviso sin lanzar la física (test lo afirma).
- [ ] PDF con 0xB7 y sin `EF BF BD`.
- [ ] Verificación en navegador headless (agent-browser) de #1, #7, #8, #18 con capturas.
- [ ] CI en verde antes del PR a staging.
