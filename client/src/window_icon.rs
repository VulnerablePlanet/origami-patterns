//! Icono de la ventana en tiempo de ejecucion (change `logo`), solo escritorio.
//!
//! Bevy 0.18 no tiene API de icono de ventana: se pone con `winit` sobre la ventana que
//! `bevy_winit` guarda en `WINIT_WINDOWS` (un `thread_local`, de ahi el `NonSendMarker`: el
//! sistema debe correr en el hilo principal). En Windows es el icono de la barra de titulo y de
//! la barra de tareas; en Linux/X11 el del gestor de ventanas. Wayland no tiene icono por
//! ventana (lo toma del `.desktop`), asi que alli `set_window_icon` no hace nada: no es un fallo.
//!
//! La ventana no existe hasta que el bucle de winit se reanuda, DESPUES de `build`, asi que el
//! sistema reintenta cada fotograma hasta que la encuentra y luego no vuelve a hacer nada.

use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy::winit::WINIT_WINDOWS;

/// PNG 64x64 RGBA derivado del maestro (`packaging/icons/make-icons.py`).
pub const WINDOW_ICON_PNG: &[u8] = include_bytes!("../../packaging/icons/icon-window.png");

/// Pixeles RGBA de 8 bits, fila a fila, ya decodificados.
#[derive(Debug, PartialEq, Eq)]
pub struct IconPixels {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Decodifica un PNG a RGBA de 8 bits. Cualquier otro formato es un error: el icono lo genera
/// `make-icons.py` y una guarda vigila su forma, asi que un PNG distinto es un archivo mal puesto.
pub fn decode_icon(png_bytes: &[u8]) -> Result<IconPixels, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|e| format!("PNG ilegible: {e}"))?;
    let info = reader.info();
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err(format!(
            "el icono debe ser RGBA de 8 bits, no {:?}/{:?}",
            info.color_type, info.bit_depth
        ));
    }
    let mut buf = vec![0; reader.output_buffer_size().ok_or("tamano de PNG desbordado")?];
    let frame = reader.next_frame(&mut buf).map_err(|e| format!("PNG ilegible: {e}"))?;
    buf.truncate(frame.buffer_size());
    Ok(IconPixels { rgba: buf, width: frame.width, height: frame.height })
}

/// El icono de `winit` a partir del PNG embebido.
pub fn window_icon() -> Result<winit::window::Icon, String> {
    let px = decode_icon(WINDOW_ICON_PNG)?;
    winit::window::Icon::from_rgba(px.rgba, px.width, px.height).map_err(|e| e.to_string())
}

/// Pone el icono a la ventana principal en cuanto exista.
fn apply_window_icon(
    _main_thread: NonSendMarker,
    window: Query<Entity, With<PrimaryWindow>>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let Ok(entity) = window.single() else { return };
    WINIT_WINDOWS.with_borrow(|windows| {
        let Some(winit_window) = windows.get_window(entity) else { return };
        // Pase lo que pase se termina: reintentar un icono que no carga seria avisar 60 veces/s.
        *done = true;
        match window_icon() {
            Ok(icon) => winit_window.set_window_icon(Some(icon)),
            Err(why) => warn!("no se pudo poner el icono de la ventana: {why}"),
        }
    });
}

/// Registra el sistema. Solo escritorio (`main.rs`); en la web el icono es el favicon.
pub struct WindowIconPlugin;

impl Plugin for WindowIconPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, apply_window_icon);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA (parche de `third_party/bevy_winit`): preguntar por una pantalla que Windows
    /// acaba de quitar responde «ya no está» en vez de cerrar la aplicación.
    #[cfg(target_os = "windows")]
    #[test]
    fn una_pantalla_desconectada_no_cierra_la_aplicacion() {
        use bevy::winit::monitor_info::read;
        assert_eq!(read(0), None);
        assert_eq!(read(0x7FFF_0001), None);
    }

    #[test]
    fn el_icono_embebido_decodifica_a_64x64_rgba() {
        let px = decode_icon(WINDOW_ICON_PNG).expect("decodifica");
        assert_eq!((px.width, px.height), (64, 64));
        assert_eq!(px.rgba.len(), 64 * 64 * 4);
    }

    #[test]
    fn el_icono_tiene_fondo_transparente_y_dibujo_opaco() {
        let px = decode_icon(WINDOW_ICON_PNG).unwrap();
        let alpha = |x: usize, y: usize| px.rgba[(y * 64 + x) * 4 + 3];
        for (x, y) in [(0, 0), (63, 0), (0, 63), (63, 63)] {
            assert_eq!(alpha(x, y), 0, "la esquina ({x},{y}) debe ser transparente");
        }
        let opacos = px.rgba.chunks_exact(4).filter(|p| p[3] == 255).count();
        assert!(opacos > 600, "el dibujo ocupa su sitio: {opacos} pixeles opacos");
    }

    #[test]
    fn winit_acepta_el_icono_embebido() {
        window_icon().expect("winit construye el icono");
    }

    #[test]
    fn un_png_que_no_es_rgba8_se_rechaza_con_un_mensaje() {
        // Un PNG de 1x1 en escala de grises, 8 bits (construido a mano con el codificador).
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 1, 1);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&[0]).unwrap();
        }
        let err = decode_icon(&out).unwrap_err();
        assert!(err.contains("RGBA"), "{err}");
        assert!(decode_icon(b"no es un png").is_err());
    }

    #[test]
    fn sin_ventana_de_winit_el_sistema_no_falla_ni_se_da_por_hecho() {
        // Headless: hay una entidad `PrimaryWindow`, pero `WINIT_WINDOWS` no la conoce (no hay
        // bucle de winit). El sistema debe seguir esperando, sin panico.
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_plugins(WindowIconPlugin);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        for _ in 0..3 {
            app.update();
        }
    }
}
