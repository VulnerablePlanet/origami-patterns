# QA de la versión nueva (desde la 0.3.0)

Todo lo que cambia respecto a la 0.3.0, y qué mirar antes de publicarla. Los comandos son de
PowerShell. Marca cada casilla; si algo falla, apunta el archivo, el paso y lo que dice la barra de
abajo.

## 1. Antes de empezar

La app de pruebas usa **la misma carpeta de proyectos** que la instalada. Cierra la app y haz una copia
(si cambiaste la carpeta en Ajustes, copia también esa):

```powershell
Copy-Item "$env:APPDATA\Origami Patterns" "$env:USERPROFILE\Origami Patterns (copia)" -Recurse
```

## 2. Pruebas automáticas

Son las del CI. Con la app cerrada, que si no falla una de ellas:

```powershell
cargo fmt --all --check
cargo clippy --workspace --exclude client --all-targets -- -D warnings
cargo clippy -p client --all-targets -- -D warnings
cargo test --workspace --exclude client --profile ci
cargo test -p client --profile ci --no-fail-fast
cargo check --target wasm32-unknown-unknown -p client -p figure-worker
```

En Windows pueden fallar por el equipo, y no por la versión, `una_pantalla_desconectada_no_cierra_la_aplicacion`
y `el_adaptador_real_no_ve_otras_instancias_desde_el_ejecutable_de_prueba`. Con otra copia del repositorio en `.claude/worktrees` falla una más.
Cualquier otra es un fallo.

## 3. Abrir la versión nueva

```powershell
cargo run --release -p client
```

## 4. Pruebas a mano

**Lo de siempre**

- [ ] Un proyecto hecho con la 0.3.0 se abre igual, y se pliega en 3D.
- [ ] Nuevo proyecto, dibujar, deshacer y rehacer, cerrar y volver a abrir: no se pierde nada.
- [ ] Exportar a FOLD y a SVG, y volver a importar lo exportado.

**Importar**

- [ ] Los 13 archivos de [`qa-importacion.md`](qa-importacion.md).
- [ ] Un `.cp` con dos hojas separadas abre la mayor y avisa de la que deja fuera.
- [ ] Un PDF que solo trae una foto dice por qué no se puede leer.

**Papel y dibujo**

- [ ] *Papel y vista* → **Rectangular**: el ancho y el alto se cambian por separado.
- [ ] **Redondo** recorta la hoja, trae rejilla radial, y `Ctrl+Z` lo deshace.
- [ ] Herramienta círculo: un círculo y un óvalo. Con la pluma de corte, recorta la hoja.
- [ ] Simetría radial: lo dibujado se repite alrededor del centro.
- [ ] Menú *Insertar*: estrella radial y giro, en papel redondo.
- [ ] De entrada solo se marcan los cruces que fallan (rojo y naranja). «Ver también los cruces correctos»
      enseña los verdes, y «Ver marcas en el lienzo» los oculta todos.

**3D**

- [ ] Un patrón de rejilla se ve plegado en segundos, y la barra va de 0 a 100 % sin saltos.
- [ ] «Las dos caras» enseña la figura por delante y por detrás, a dos colores.
- [ ] Al salir y volver a entrar no se pliega otra vez; está el botón «Afinar el movimiento».
- [ ] Un patrón con círculos curvos sale con el aviso «Plegado aproximado».
- [ ] Ryujin 3.5 (`.cp` propio, no está en el repositorio): se abre la hoja mayor. El de la comunidad no
      pliega tal cual, por errores del dibujo: ver
      [`estudio-plegado-3d-rapido.md`](estudio-plegado-3d-rapido.md).

**Árbol**

- [ ] «Cuerpo ancho» y «Añadir cresta» cambian el patrón, y se pliega.
- [ ] «Patrón simétrico» da un patrón simétrico.

**Chat y agentes** (hace falta una clave o una cuenta)

- [ ] Pedir una figura: enseña el árbol, luego el patrón 2D, y pregunta antes de pasar al 3D.
- [ ] Entrar con la cuenta de ChatGPT. Si no funciona, ocultarlo en esta versión.
- [ ] Un agente externo por MCP crea y pliega un patrón sencillo.

## 5. Construir la versión

1. Fusionar en `staging`, en orden: #47, #48 y esta rama. CI en verde.
2. Subir la versión en `[workspace.package].version` del `Cargo.toml` raíz.
3. **Ensayo**, que no publica nada: `gh workflow run release.yml --ref <rama>`. Deja los instaladores como
   artefactos durante 7 días.
4. Instalar el `.exe` encima de la 0.3.0 y repetir «Lo de siempre» con él.
5. Fusionar `staging` en `main`, crear la etiqueta `vX.Y.Z` y subirla. **Esto sí publica**, y avisa a
   quien tenga la app instalada.

Detalles en el [`README`](../README.md), «Publicar un release».
