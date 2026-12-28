# Web beta en GitHub Pages

Pedido el 2026-12-24, tras publicar la v0.3.0. Contexto en `docs/arquitectura.md`.

## Qué cambia

1. **Pantalla de carga** con lo descargado y lo que falta, y un mensaje si el navegador no tiene
   WebGL 2 (sin bajar la aplicación) o si la descarga falla.
2. **Los fallos no se pierden:** el mensaje se guarda en el navegador, la página dice que se ha parado
   y ofrece recargar, y al volver se puede reportar.
3. **El 3D no enseña el papel de ejemplo** como si fuera el del usuario. También en escritorio. Si no
   hay nada en marcha ni papel que enseñar, el lienzo dice cómo conseguirlo.
4. **El cálculo del plegado funciona en una subcarpeta** del dominio: buscaba sus archivos en la raíz.
5. **`web.yml`** compila y publica, solo a mano y solo desde `main`.

## Criterios

| Criterio | Cómo se comprueba |
| --- | --- |
| Se ve el avance y desaparece al abrir | Navegador, con la compilación de producción en una subcarpeta |
| Sin WebGL 2 no se descarga la aplicación | Navegador, con WebGL 2 anulado |
| Un fallo se guarda y se ofrece reportarlo una vez | Navegador, provocando un pánico real |
| El ejemplo no se ve hasta pedir un papel | `el_papel_de_ejemplo_no_se_ve` |
| El plegado se calcula en una subcarpeta | `el_worker_se_busca_en_la_carpeta_de_la_pagina` y navegador |

## Fuera

Chat, agentes e imagen de referencia en la web; cuentas; dominio propio.
