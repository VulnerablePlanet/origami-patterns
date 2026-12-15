# unfolded-crease Specification

## Purpose

«Sin plegar» es un estado válido de un tramo (p. ej. bisagra que Lang & Demaine dejan sin plegar), persistente y distinto de una arista auxiliar.

## Requirements

### Requirement: estado «sin plegar»

Un tramo MUST poder estar «sin plegar», equivalente a `CreaseAssignment::Flat` para el motor, pero conservando su identidad de trazo y su rol. Lo decide el resolvedor o el usuario; la geometría MUST NOT cambiar.

#### Scenario: bisagra sin plegar en la solución
- GIVEN el dragón resuelto
- WHEN el resolvedor deja bisagras azules sin plegar
- THEN esos tramos siguen en el documento con rol `Bisagra` y estado «sin plegar»
- AND `diagnose_flat` da `Flat` con 0 hallazgos

### Requirement: persistencia

El estado «sin plegar» MUST sobrevivir a guardar y reabrir `.origami`, y MUST exportarse a FOLD como `F`. La versión del formato (`PROJECT_VERSION`) MUST subir a 2 SOLO si el documento contiene algún trazo «sin plegar»; sin ninguno MUST escribirse versión 1, idéntica a la de hoy. Un lector antiguo ante versión 2 MUST avisar en vez de plegar en silencio; los `.origami` antiguos (versión 1) MUST abrir sin cambios.

#### Scenario: ida y vuelta
- GIVEN un documento con tramos «sin plegar»
- WHEN se guarda y se reabre `.origami`
- THEN los mismos tramos conservan estado y rol

#### Scenario: exportar FOLD
- GIVEN un documento con tramos «sin plegar»
- WHEN se exporta FOLD
- THEN esos tramos llevan `F` en `edges_assignment`

#### Scenario: versión 1 sin «sin plegar»
- GIVEN un documento sin ningún trazo «sin plegar»
- WHEN se guarda `.origami`
- THEN el archivo lleva versión 1 y es idéntico al que se escribe hoy

#### Scenario: versión 2 con «sin plegar»
- GIVEN un documento con algún trazo «sin plegar»
- WHEN se guarda `.origami`
- THEN el archivo lleva versión 2
- AND un lector antiguo que lo abre muestra un aviso y NO pliega en silencio las bisagras

#### Scenario: `.origami` antiguo
- GIVEN un `.origami` sin el campo
- WHEN se abre
- THEN abre sin error y ningún tramo queda «sin plegar»

### Requirement: exportar «sin plegar» a otros formatos

Al exportar, un tramo «sin plegar» MUST salir como: FOLD → `F`; `.cp` → código de auxiliar (4); SVG y PDF → trazo gris de construcción.

#### Scenario: exportar `.cp`, SVG y PDF
- GIVEN un documento con tramos «sin plegar»
- WHEN se exporta a `.cp`, SVG o PDF
- THEN en `.cp` llevan el código de auxiliar y en SVG/PDF son trazo gris de construcción

#### Scenario: reimportar fuera de `.origami`
- GIVEN un archivo FOLD, `.cp`, SVG o PDF exportado con tramos «sin plegar»
- WHEN se reimporta
- THEN esos tramos vuelven como `Referencia`
- AND se pierde la identidad «sin plegar» (solo `.origami` la conserva)

## Fuera de alcance

- La edición manual de «sin plegar» (marcar/desmarcar un tramo con Ctrl+Z) y la edición del rol: fase posterior. En este cambio «sin plegar» solo lo decide el resolvedor.
