# Delta for desktop-packaging

## MODIFIED Requirements

### Requirement: desinstalación que no toca datos

El desinstalador MUST borrar sus archivos y sus claves de registro, y MUST NOT borrar proyectos, configuración, caché de pista ni registros. Tras desinstalar, `.origami` MUST NOT quedar apuntando a nuestro ProgID: el valor `(default)` de `HKCU\Software\Classes\.origami` MUST eliminarse si es nuestro ProgID o está vacío; si es de otro programa MUST conservarse o restaurarse (incluido un `_backup` ya envenenado con nuestro ProgID). [G][M]
(Previously: borraba sus claves, pero el `(default)` de `.origami` quedaba huérfano apuntando a nuestro ProgID)

#### Scenario: desinstalar con datos presentes
- GIVEN proyectos, `config.json`, caché y registros del usuario
- WHEN se desinstala
- THEN INSTDIR y las claves de asociación desaparecen
- AND los datos del usuario siguen intactos

#### Scenario: el script no contiene borrados de datos
- GIVEN la plantilla NSIS
- WHEN se inspeccionan sus `RMDir`/`Delete`
- THEN ninguno apunta a `data_local_dir` ni a la carpeta de proyectos [G]

#### Scenario: `.origami` no queda huérfano
- GIVEN el editor instalado con `(default)` de `.origami` = nuestro ProgID
- WHEN se desinstala
- THEN `HKCU\Software\Classes\.origami` no conserva ese `(default)` [M]

#### Scenario: `(default)` de otro programa se respeta
- GIVEN `(default)` de `.origami` apuntando a otro ProgID
- WHEN se desinstala
- THEN no se borra ni se sobrescribe con el nuestro

#### Scenario: la plantilla borra solo valores propios o vacíos
- GIVEN la plantilla NSIS y una copia mutada que borra el `(default)` incondicionalmente
- WHEN corre la guarda
- THEN pasa con la plantilla real y falla con la copia mutada [G]

## ADDED Requirements

### Requirement: desinstalación pasiva con `/P`

`uninstall.exe /P` MUST ejecutarse sin asistente ni diálogos (`un.onInit` lee `/P` y las páginas del desinstalador respetan el modo pasivo), conservando el resto de comportamientos de la desinstalación (incluido no borrar datos del usuario). La actualización pasiva MUST NOT ejecutar el desinstalador anterior con interfaz. [G][M]

#### Scenario: desinstalar con /P
- GIVEN el editor instalado
- WHEN se ejecuta `uninstall.exe /P`
- THEN no se muestra ninguna ventana y el programa queda desinstalado [M]

#### Scenario: las páginas del desinstalador se saltan en pasivo
- GIVEN la plantilla NSIS
- WHEN se inspeccionan las páginas del desinstalador
- THEN cada una invoca el salto de pasivo (`un.SkipIfPassive`) y `un.onInit` procesa `/P` [G]

#### Scenario: la actualización pasiva no se ve afectada
- GIVEN una actualización pasiva sobre una instalación previa
- WHEN corre el instalador
- THEN `PageReinstall` salta en modo pasivo y no se muestra el desinstalador viejo [G]

#### Scenario: desinstalación interactiva sigue disponible
- GIVEN el editor instalado
- WHEN se ejecuta `uninstall.exe` sin `/P`
- THEN se muestra el asistente de siempre [M]
