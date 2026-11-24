# desktop-packaging Specification

## Purpose

Instaladores de escritorio (NSIS, `.deb`, AppImage) con asociaciones de archivo no invasivas y desinstalación que respeta los datos. Etiquetas: [P] test puro, [G] guarda que lee la configuración del repo, [M] verificación manual.

## Requirements

### Requirement: instalación por usuario sin administrador

El instalador NSIS MUST instalar en `$LOCALAPPDATA\Programs\Origami Patterns` sin pedir elevación. [G][M]

#### Scenario: instalación sin administrador
- GIVEN un usuario sin privilegios de administrador
- WHEN ejecuta el `.exe`
- THEN instala sin aviso UAC en `$LOCALAPPDATA\Programs\Origami Patterns`

#### Scenario: la plantilla declara nivel de usuario
- GIVEN la plantilla NSIS del repo
- WHEN se lee la configuración del empaquetado
- THEN el modo es por usuario y `INSTDIR` no es `$PROGRAMFILES` ni `$LOCALAPPDATA\Origami Patterns` [G]

### Requirement: asociaciones sin robar el predeterminado

`.origami` MUST asociarse como tipo propio; `.cp`, `.fold`, `.svg` y `.pdf` SHALL registrarse solo en «Abrir con» (OpenWithProgids) y NEVER fijarse como predeterminados. [G][M]

#### Scenario: doble clic en .origami
- GIVEN el editor instalado
- WHEN el usuario hace doble clic en un `.origami`
- THEN se abre con Origami Patterns

#### Scenario: .svg conserva su predeterminado
- GIVEN un `.svg` asociado a otro programa
- WHEN se instala el editor
- THEN el predeterminado no cambia y el editor aparece en «Abrir con»

### Requirement: desinstalación que no toca datos

El desinstalador MUST borrar sus archivos y sus claves de registro, y MUST NOT borrar proyectos, configuración, caché de pista ni registros. [G][M]

#### Scenario: desinstalar con datos presentes
- GIVEN proyectos, `config.json`, caché y registros del usuario
- WHEN se desinstala
- THEN INSTDIR y las claves de asociación desaparecen
- AND los datos del usuario siguen intactos

#### Scenario: el script no contiene borrados de datos
- GIVEN la plantilla NSIS
- WHEN se inspeccionan sus `RMDir`/`Delete`
- THEN ninguno apunta a `data_local_dir` ni a la carpeta de proyectos [G]

### Requirement: licencias en el paquete

Cada paquete MUST incluir `LICENSE` (Apache-2.0) y `THIRD_PARTY_LICENSES.html`. [CI]

#### Scenario: paquete con licencias
- GIVEN un paquete producido por el CI
- WHEN se lista su contenido
- THEN contiene ambos archivos; en el `.deb`, `THIRD_PARTY_LICENSES.html` está en `usr/share/doc/origami-patterns/` (ruta estándar de Debian) [G]

### Requirement: versión única y nombre del binario

`[workspace.package]` MUST fijar versión y licencia Apache-2.0 en los 10 paquetes, y el binario MUST llamarse `origami-patterns` sin alterar el nombre del wasm web (`client`). [G]

#### Scenario: paquetes heredan versión
- GIVEN los `Cargo.toml` de los paquetes
- WHEN se leen
- THEN todos usan `version.workspace = true` y `license.workspace = true`

#### Scenario: web intacta
- GIVEN `client/index.html`
- WHEN se lee
- THEN NO declara `data-target-name` ni `data-bin` (D7: ese atributo rompe `trunk build`; sin él Trunk nombra `client-<hash>.js` por el paquete)
