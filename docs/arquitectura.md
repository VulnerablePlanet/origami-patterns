# Arquitectura: cómo está hoy y hacia dónde va

Evaluación del 2026-12-24, hecha sobre la rama `feat/imagen-a-arbol`. Los datos salen del código, no
de los planes: lo que aún no existe está marcado como PROPUESTO.

## 1. El sistema hoy

Todo ocurre en el equipo del usuario. No hay ningún servidor nuestro en marcha: GitHub guarda el
código, los instaladores y el aviso de versión nueva.

```mermaid
flowchart LR
    user([Usuario])
    agent["Agente externo<br/>Claude Code, Codex…"]

    subgraph pc["Equipo del usuario"]
        app["Editor de escritorio<br/>Windows y Linux"]
        files[("Carpeta de proyectos<br/>archivos .origami")]
        keys[("Almacén de credenciales<br/>del sistema")]
    end

    subgraph gh["GitHub"]
        repo["Repositorio público"]
        rel["Instaladores firmados"]
        feed["latest.json en Pages"]
    end

    llm["Proveedor de modelos<br/>elegido por el usuario"]

    user --> app
    app <--> files
    app <--> keys
    agent -- "MCP en 127.0.0.1, con clave" --> app
    app -- "chat, con la clave del usuario" --> llm
    app -- "¿hay versión nueva?" --> feed
    app -- "descarga verificada" --> rel
    repo -- "etiqueta vX.Y.Z" --> rel
    rel --> feed
```

## 2. Los paquetes y quién depende de quién

Las flechas van de quien usa a quien es usado. La regla se cumple: `engine` no conoce a nadie, y
nada depende de `client`.

```mermaid
flowchart TD
    client["client<br/>ventana, 2D, 3D (Bevy + egui)"]
    worker["figure-worker<br/>cálculo aparte en la web"]
    chat["agent-chat<br/>chat y proveedores"]
    mcp["mcp-server<br/>servidor MCP local"]
    tools["agent-tools<br/>contrato de herramientas"]
    proto["figure-protocol<br/>figura final, plegado, montes y valles"]
    store["project-store<br/>proyectos en disco o navegador"]
    formats["formats<br/>.origami, FOLD, CP, SVG, PDF, PNG"]
    core["editor-core<br/>documento, árbol, deshacer"]
    data["data<br/>gramática y conjunto de datos"]
    engine["engine<br/>geometría, física, teoremas"]

    client --> chat & mcp & tools & store & proto & formats & core & data
    worker --> proto
    chat --> mcp
    mcp --> tools
    tools --> proto & core
    proto --> formats & core
    store --> formats & core
    formats --> core
    core --> data & engine
    data --> engine

    subgraph off["Apartado: la IA antigua, oculta desde la v0.2.2"]
        ai["ai-service"] --> pers["persistence<br/>PostgreSQL"]
    end
    pers --> data
```

Para no llenar el dibujo se omiten las flechas directas a `engine`, que casi todos usan.

| Paquete | Líneas de Rust, pruebas incluidas |
| --- | ---: |
| `client` | 94 200 |
| `engine` | 73 000 |
| `formats` | 20 600 |
| `editor-core` | 13 900 |
| `figure-protocol` | 11 800 |
| `project-store` | 8 100 |
| `agent-chat`, `agent-tools`, `mcp-server` | 6 400 |
| `ai-service`, `persistence`, `data` | 2 800 |

## 3. El camino de una figura

```mermaid
flowchart LR
    img["Imagen"] -- "la mira el modelo del chat" --> tree
    hand["Dibujo a mano<br/>o plantilla"] --> tree
    tree["Árbol<br/>lo corrige el usuario"] -- "generador por rejilla" --> cp
    imp["Archivo importado"] --> cp
    draw["Trazos a mano"] --> cp
    cp["Patrón 2D"] -- "montes y valles" --> cp
    cp -- "teoremas locales" --> warn["Avisos sobre el lienzo"]
    cp --> flat["Figura final<br/>orden de las capas"]
    flat --> anim["Plegado 3D<br/>por etapas"]
    cp --> exp["Exportar"]
```

Lo importante de este diseño: **el modelo de lenguaje propone y el motor garantiza.** Ningún modelo
calcula pliegues.

## 4. Escritorio y web

Es el mismo código. La web también calcula en el equipo del usuario: para publicarla basta un
alojamiento de archivos.

```mermaid
flowchart LR
    common["Código común<br/>editor 2D, árbol, 3D, formatos, motor"]
    common --> desk["Escritorio"]
    common --> web["Web (WASM)"]

    desk --> d1["Proyectos en una carpeta"]
    desk --> d2["Cálculo en varios hilos"]
    desk --> d3["Chat, agentes, imagen de referencia"]
    desk --> d4["Registro de fallos en archivo"]
    desk --> d5["Se actualiza sola"]

    web --> w1["Proyectos en el navegador (OPFS)"]
    web --> w2["Cálculo pesado en un Web Worker"]
    web --> w3["Sin chat, agentes ni imagen"]
    web --> w4["Sin registro de fallos"]
    web --> w5["Siempre la última versión"]
```

### Estado real de la web

Comprobado el 2026-12-24 con `trunk build --release` y Chrome en Windows:

| Prueba | Resultado |
| --- | --- |
| Compila para producción | Sí. El CI lo repite en cada PR |
| Crear proyecto, plantilla «Pájaro», generar patrón | Funciona |
| Plegado 3D completo, de 0 a 100 % | Funciona, calculado en el Web Worker en alrededor de un minuto |
| El proyecto sigue ahí al recargar | Sí |
| Tamaño | 43,7 MB; 12,5 MB comprimida |
| Publicada | **No.** No hay ninguna dirección ni paso que la suba |

Sin comprobar: Firefox, Safari, móviles y tabletas.

Antes de publicarla hay que resolver:

1. **La página sale en negro mientras descarga.** Hace falta un indicador de carga y un mensaje si el
   navegador no sirve o algo falla.
2. **La ruta.** El paquete espera estar en la raíz del dominio; en una subcarpeta queda en negro si no
   se compila con `--public-url`.
3. **Los fallos no se guardan** en ningún sitio (sección 7).
4. **Mientras se calcula el plegado se ve un papel de ejemplo**, no el del usuario. Se vio en la web
   al entrar en «Vista 3D» sin simular antes; falta mirar si pasa en el escritorio.
5. **Compilarla siempre en el CI.** Hecha en un equipo personal, el archivo lleva dentro rutas con el
   nombre de su usuario.

### Dónde alojarla

| Opción | Coste | A favor | En contra |
| --- | --- | --- | --- |
| **GitHub Pages** (recomendada para la beta) | Gratis | Ya se usa para el aviso de versión; un paso más en el CI | 100 GB al mes orientativos, unas 8 000 descargas completas si va comprimida; no admite un negocio encima |
| Cloudflare | Gratis | Podría llevar también el receptor de reportes | Tope de 25 MiB por archivo: hoy la web **no cabe** |
| Servidor propio | Mensual | Control total, necesario cuando haya cuentas | Mantenerlo, sin que hoy aporte nada |

## 5. Del código al usuario

```mermaid
flowchart LR
    branch["Rama"] -- "PR" --> ci{"CI en GitHub<br/>pruebas, estilo, web"}
    ci --> staging["staging"]
    staging -- "PR" --> main["main"]
    main -- "etiqueta" --> release["release.yml<br/>Windows y Linux, firma"]
    release --> users["Usuarios<br/>aviso y actualización"]
    staging -. "PROPUESTO" .-> beta["Web beta"]
    main -. "PROPUESTO" .-> prod["Web publicada"]
```

## 6. Evaluación

### Lo que está bien

- **Las dependencias van en un solo sentido.** El motor se prueba sin ventana, y por eso el mismo
  cálculo sirve al escritorio, a la web, al chat y a los agentes.
- **Una sola puerta para escribir.** Chat y agentes cambian el documento por `agent-tools`, con
  revisión, todo o nada y un Ctrl+Z por cambio. No hay un camino aparte para la IA.
- **Nada obligatorio en la nube.** Sin conexión solo faltan el chat y el aviso de versión.
- **Entrega seria:** CI en cada PR, instaladores firmados y actualización verificada.

### Lo que hay que atender

| # | Riesgo | Dato | Qué haría |
| --- | --- | --- | --- |
| 1 | **Trabajo acumulado sin integrar** | 26 commits y unas 31 000 líneas por delante de `staging`. El CI solo corre en los PR: nada de esto ha pasado por él | Integrarlo ya, antes de escribir más. Es lo más urgente |
| 2 | **No nos enteramos de los fallos** | El registro queda en el equipo del usuario, y la web ni lo guarda | El reporte de errores (sección 7) |
| 3 | **`client` concentra demasiado** | 94 200 líneas, cuatro de cada diez; ocho archivos pasan de 2 500 | No reescribir. Sacar piezas a su paquete cuando se toquen, empezando por la lógica que no pinta |
| 4 | **La IA antigua sigue en casa** | `ai-service`, `persistence` y PostgreSQL se compilan y prueban en cada CI sin que nadie los use | Decidir: sacarlos del espacio de trabajo o archivarlos |
| 5 | **Dos planes sin construir** | ADR-0010 y 0011 describen web con cuentas y Zitadel | Mantenerlos aparcados: publicar la web no los necesita |
| 6 | **Copia parcheada de `bevy_winit`** | Hay que rehacerla o quitarla al subir de Bevy | Ya documentado en su `PATCH.md` |

## 7. PROPUESTO: reporte de errores

El usuario pulsa «Reportar un problema» en Ayuda, o en el aviso que sale al volver a abrir tras un
cierre inesperado. Ve **exactamente** lo que se va a mandar y decide.

### Fase 1: sin servidor

```mermaid
sequenceDiagram
    actor U as Usuario
    participant E as Editor
    participant G as GitHub (navegador)
    actor M as Tú

    U->>E: Reportar un problema
    E->>E: Reúne versión, sistema, gráfica y último fallo
    E->>E: Quita rutas, nombres y claves
    E->>U: Vista previa editable
    U->>E: Continuar
    E->>G: Abre el issue ya escrito
    U->>G: Lo envía con su cuenta de GitHub
    G->>M: Issue con la etiqueta «bug»
```

Hecha el 2026-12-24 (`openspec/changes/reporte-de-errores`). Dos límites de GitHub mandan en el diseño:

- **La etiqueta la pone un flujo del repositorio**, no el editor: pedirla en la dirección da un 404 a
  quien no tiene permiso para etiquetar.
- **La dirección no pasa de 6 000 caracteres**, porque desde 7 000 GitHub falla. Si el reporte no cabe,
  el editor lo copia y pide pegarlo.

Funciona igual en escritorio y en web, y no guarda ningún secreto. Su límite: hace falta cuenta de
GitHub, y el patrón hay que adjuntarlo a mano.

### Fase 2: sin cuenta de GitHub

```mermaid
flowchart LR
    form["Mismo formulario"] -- "JSON pequeño" --> relay["Receptor<br/>una función en la nube"]
    relay --> check{"¿Tamaño, frecuencia<br/>y formato válidos?"}
    check -- "no" --> drop["Se rechaza y el editor<br/>ofrece la fase 1"]
    check -- "sí" --> same{"¿Mismo fallo<br/>ya reportado?"}
    same -- "sí" --> count["Suma uno al existente"]
    same -- "no" --> inbox["Issue en un repositorio<br/>PRIVADO de entrada"]
    inbox -- "tú lo revisas" --> public["Issue público"]
```

- **La clave de GitHub vive solo en el receptor.** Dentro del editor la podría sacar cualquiera: el
  código y los instaladores son públicos.
- **Entrada privada** porque un texto anónimo puede traer correo basura o datos personales, y
  publicarlo directamente lo pondría a tu nombre.

### Del reporte al arreglo

```mermaid
flowchart LR
    issue["Issue"] --> triage["Tú: ¿es real?"]
    triage -- "etiqueta «confirmado»" --> repro["Prueba que falla"]
    repro --> fix["Arreglo en una rama"]
    fix --> pr["PR con CI"]
    pr --> rel["Versión nueva"]
    rel --> close["Se cierra y se avisa"]
```

Un agente puede hacer desde «Prueba que falla» hasta el PR. **Nunca antes de tu etiqueta:** el texto
de un issue lo escribe cualquiera, y puede traer órdenes para engañar al agente.

## 8. PROPUESTO: orden

```mermaid
flowchart LR
    a["1. Integrar en staging"] --> b["2. Reporte, fase 1"]
    b --> c["3. Versión 0.3.0"]
    c --> d["4. Web beta"]
    d --> e["5. Reporte, fase 2"]
    e --> f["6. Cuentas y comunidad"]
```

El reporte va antes que la web a propósito: así la web nace sabiendo avisar cuando falla.

## Fuentes de los límites citados

- [Límites de GitHub Pages](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits)
- [Límites de archivos estáticos en Cloudflare Workers](https://developers.cloudflare.com/workers/static-assets/billing-and-limitations/)
- [Crear un issue con parámetros en la dirección](https://docs.github.com/en/issues/tracking-your-work-with-issues/using-issues/creating-an-issue)
- [Permisos y caducidad de las claves de una GitHub App](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/generating-an-installation-access-token-for-a-github-app)
