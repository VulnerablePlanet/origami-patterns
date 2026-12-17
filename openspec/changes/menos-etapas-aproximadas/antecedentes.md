# Antecedentes de `menos-etapas-aproximadas`

Informe completo: `openspec/changes/archive/2026-12-15-secuencia-plegado-3d/linea-base.md` (partes A a G, 2026-12-14, código medido en `765baca`). Los experimentos están en la rama `spike/tope-por-etapa`, sin fusionar. Cifras copiadas de ese informe.

Lo ya medido y descartado:

- **Subir topes**: dar más trabajo solo arregla 4 etapas pequeñas (las invertidas del 5x5 y del 6x6). Ningún colapso llega por subir el tope.
- **Causa**: el 79,6 % de la barra aproximada es `Collapse`, pero por causa hay tres y ninguna llega al 50 % de la puerta. El corte temprano se equivoca en dos patrones (3x3_FC y 4x4).
- **M (acercamiento con el muelle que ya existe)**: baja el estirado p99 de los 7 patrones afectados por debajo de 0,10, pero el traspaso sube en 6 de los 7, el dragón tarda 189 s y las caras se curvan entre 2,5 y 11 veces más que en la base.
- **Calendario por profundidad de capa (b)**: pliega GM16 entero sin aproximar nada, pero no funciona en los demás colapsos difíciles y, aplicado siempre, estropea un patrón que hoy va bien.
- **M con resistencia ligera entre capas (parte F)**: cruces menos hondos, pero no quita la arruga, sube el traspaso por barra y cambia qué etapas llegan sin patrón claro. No se recomienda.
- **Orden del rescate (parte G)**: subobjetivos por profundidad (s4), rampa (g10) y muelle retrasado por nodo (a6) no bajan el curvado de forma clara (sigue entre 2,4 y 7 veces el de la base) y el traspaso sube respecto a M en 4x4 y Bookman. Hipótesis «la arruga viene de que no hay orden» refutada: lo que mueve el papel en M es el muelle de posición, no los objetivos de ángulo.
- **Único hallazgo útil**: g10 certifica GM16 entero (229 391 u frente a 512 000 de (b)), pero con más traspaso y la hoja curvada; una etapa de un patrón.

Sin saberse (parte G): qué movimiento saldría de un muelle hacia hitos intermedios de **posición** (no existen; fabricarlos por interpolación es lo que estira), y si las variantes ordenadas se comportarían distinto en 5x5, 6x6, dragón o 3x3_FC.

Partes H e I (posturas intermedias reales; caras más rígidas en el rescate y en la marcha normal, 2026-12-15): [investigacion-posturas.md](investigacion-posturas.md).
