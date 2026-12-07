# Informe de archivo: actualizacion-automatica

**Cambio**: actualizacion-automatica
**Archivado**: 2026-12-07
**Estado**: COMPLETO. C.4 (E2E real v0.1.0 a v0.1.1) y C.5 cerradas con evidencia.
**Almacén de artefactos**: openspec

## Resumen

«Actualizar ahora» en la app de escritorio: descarga del paquete de la plataforma, verificación minisign con dos claves embebidas (principal y reserva), cierre ordenado e instalación (NSIS en Windows, AppImage con cambio atómico en Linux), siempre a petición del usuario. El pipeline de release firma sin compilar y publica el feed el último. Entregado en `v0.1.0` (pipeline) y verificado de punta a punta en el salto real `v0.1.0` a `v0.1.1`.

## Especificaciones sincronizadas con `openspec/specs/`

| Dominio | Acción | Detalle |
|---------|--------|---------|
| auto-update | Creada (capacidad nueva, sin base) | 15 requisitos copiados tal cual |
| release-pipeline | Modificada | ADDED 5: job de firma sin compilación; secretos de firma acotados; orden de publicación con el feed el último; ensayo con clave efímera sin publicar; herramientas de empaquetado fijadas. MODIFIED 4: Release con sumas; ensayo sin publicación; jobs existentes intactos; sin rastro de GitLab ni runner propio |
| update-notice | Modificada | MODIFIED 4: origen del feed; solo releases publicadas y estables; silencio sin red o con error; aviso sin acción automática. ADDED 1: enlaces del aviso permitidos. REMOVED 1: enlaces del repo permitidos (motivo: sustituido por «enlaces del aviso permitidos», que acota los destinos al feed y a las Releases del repo) |

Todos los MODIFIED/REMOVED encontraron su requisito en la spec base; ningún conflicto.

## Estado de las tareas

Todas `[x]`. C.4 cerrada con la evidencia del E2E real (ver `tasks.md`):

- 2026-12-06 (UTC-5): v0.1.0 OFICIAL instalada en el PC del usuario con sus datos reales; foto «antes» verificada por hash (32 archivos de datos, 85,3 MiB, 10 registros).
- La 0.1.0 mostró «Hay una versión nueva: v0.1.1.» con «Actualizar ahora». Descarga completa de `origami-patterns-0.1.1-setup.exe` (15 981 445 B) con SHA256 igual al `.sha256` de la Release; la app se cierra, corre el instalador y la 0.1.1 se reabre sola (19:38:19 a 19:38:26).
- Foto «después»: ningún proyecto ni `config.json` cambió; sin `lock.json`; accesos directos y asociación `.origami` intactos.
- Release v0.1.1 (ejecución 47717032052): 11 assets, `SHA256SUMS` OK, firmas minisign válidas con `packaging/keys/principal.pub`, feed de Pages idéntico al `latest.json` de la Release.

## Desviaciones y notas conocidas

- El instalador descargado queda en `%TEMP%\origami-patterns-update` hasta el siguiente arranque pasados 10 min (diseñado, cubierto por tests; no re-verificado a mano).
- La no auto-notificación de la 0.1.1 sobre sí misma la cubren tests (`is_newer` estricto), no el E2E.
- `instalador-escritorio` (archivado, no se edita) dejó su 7.7 punto 3 («aviso con una versión más nueva») remitido a esta C.4: queda CUBIERTO por el E2E descrito arriba.
- No hubo `verify-report.md` propio: la verificación fue la del propio apply (tareas con evidencia) y la C.4.

## Artefactos archivados

`exploration.md`, `proposal.md`, `design.md`, `specs/` (delta), `tasks.md`, `apply-progress.md`.
