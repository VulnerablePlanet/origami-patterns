# Delta for pattern-import

## ADDED Requirements

### Requirement: SVG vectorizado abre una alerta accionable

El rechazo de un SVG que es una imagen vectorizada (p. ej. potrace) MUST emitir un `ImportAlert` con diálogo que indique cómo seguir (importar el PNG original o el `.cp`/FOLD), no solo texto en la barra de estado. [S]

#### Scenario: SVG de potrace
- GIVEN un SVG vectorizado
- WHEN se importa
- THEN se abre el diálogo de alerta con la salida accionable

#### Scenario: otro error
- GIVEN un fichero ilegible
- WHEN se importa
- THEN el comportamiento (barra de estado) no cambia

## ADDED Requirements (lote E)

### Requirement: un solo «Abrir» a la vista

Solo el aviso del ÚLTIMO proyecto importado MUST ofrecer «Abrir»; los avisos de importaciones anteriores se retiran (ver user-feedback-messages). [S]

#### Scenario: dos importaciones seguidas
- GIVEN dos importaciones consecutivas
- WHEN se mira la lista de avisos
- THEN solo hay un botón «Abrir» y lleva al último proyecto importado
- Cubierto por: `el_abrir_de_los_avisos_es_solo_el_del_ultimo_proyecto_importado`
