# `bevy_winit` 0.18.1 con un parche

Copia de `bevy_winit` 0.18.1 de crates.io (MIT o Apache-2.0, licencias en esta carpeta), usada por
`[patch.crates-io]` en el `Cargo.toml` raíz.

**Por qué.** La aplicación se cerraba sola en Windows al apagarse o desconectarse una pantalla:
`winit` 0.30.13 hace `unwrap()` del fallo 1461 («identificador de monitor no válido») al leer el
tamaño y el nombre. En la rama 0.30 de `winit` sigue igual, y 0.31 aún es beta.

**Qué cambia.** Solo cuatro cosas, buscables por `ORIGAMI PATTERNS PATCH`:

- `src/monitor_info.rs` (nuevo): lee la pantalla con una sola llamada que puede fallar.
- `src/system.rs`, `create_monitors`: si la pantalla ya no existe se salta; se reintenta en la
  vuelta siguiente del bucle de eventos.
- `src/lib.rs`: declara ese módulo y pasa `unsafe_code` de `forbid` a `deny`, por esa llamada.
- `Cargo.toml`: `windows-sys` 0.52 en Windows, la misma versión que ya usa `winit`.

**Cuándo quitarlo.** Al subir a un Bevy cuyo `winit` no aborte ahí: borrar esta carpeta y la
entrada de `[patch.crates-io]`, y el test `una_pantalla_desconectada_no_cierra_la_aplicacion`.
