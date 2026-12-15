#!/usr/bin/env python3
"""Regenera los iconos de la aplicacion.

Uso, desde la raiz del repositorio (requiere Pillow y numpy):

    python packaging/icons/make-icons.py                 # solo deriva desde logo.png
    python packaging/icons/make-icons.py <original.png>  # ademas rehace logo.png

`logo.png` es el MAESTRO versionado (1024x1024, fondo transparente, margen uniforme): del se
derivan, de forma reproducible y sin red, todos los demas ficheros de esta carpeta:

    icon.png      256x256  (cargo-packager: AppImage/.desktop, plan de linux_integration.rs)
    icon-window.png 64x64   (icono de ventana en runtime: client/src/window_icon.rs)
    icon.ico      16,24,32,48,64,256 (instalador NSIS y recurso del .exe, client/build.rs)
    favicon.png   48x48    (web: client/favicon.png, lo copia Trunk)

Si se da el original (fondo negro liso), el fondo se quita rellenando DESDE LAS ESQUINAS con una
tolerancia sobre el canal maximo: los contornos azul marino son mucho mas claros que el fondo y
no se tocan. Los pixeles del borde se suavizan (alfa por brillo) y se des-premultiplican.
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage  # noqa: F401  (ver abajo: fallback sin scipy)

HERE = Path(__file__).resolve().parent
MASTER = HERE / "logo.png"
BG_TOL = 22      # canal maximo <= TOL se considera fondo
FEATHER = 48     # brillo a partir del cual un pixel de borde es opaco
MARGIN = 0.04    # margen uniforme, fraccion del lado


def cut_background(src: Image.Image) -> Image.Image:
    rgb = np.asarray(src.convert("RGB")).astype(np.float32)
    mx = rgb.max(axis=2)
    dark = mx <= BG_TOL
    lab, _ = ndimage.label(dark)  # componentes 4-conexas de pixeles oscuros
    corners = {lab[0, 0], lab[0, -1], lab[-1, 0], lab[-1, -1]} - {0}
    bg = np.isin(lab, list(corners))
    band = ndimage.binary_dilation(bg, iterations=3) & ~bg  # borde del fondo hacia dentro
    alpha = np.ones_like(mx)
    alpha[bg] = 0.0
    alpha[band] = np.clip(mx[band] / FEATHER, 0.0, 1.0)
    out = rgb.copy()
    a = alpha[band][:, None]
    out[band] = np.clip(rgb[band] / np.maximum(a, 1e-3), 0, 255)  # des-premultiplica sobre negro
    rgba = np.dstack([out, alpha * 255.0]).round().astype(np.uint8)
    return Image.fromarray(rgba, "RGBA")


def square_trim(img: Image.Image, size: int = 1024) -> Image.Image:
    box = img.getchannel("A").point(lambda v: 255 if v > 8 else 0).getbbox()
    img = img.crop(box)
    side = max(img.size)
    inner = round(size * (1 - 2 * MARGIN))
    scale = inner / side
    img = img.resize((round(img.width * scale), round(img.height * scale)), Image.LANCZOS)
    canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    canvas.paste(img, ((size - img.width) // 2, (size - img.height) // 2), img)
    return canvas


def main() -> None:
    if len(sys.argv) > 1:
        square_trim(cut_background(Image.open(sys.argv[1]))).save(MASTER, optimize=True)
        print("maestro:", MASTER)
    master = Image.open(MASTER).convert("RGBA")
    # Reducir en pasos con LANCZOS; el alfa se pondera para no sangrar color del fondo.
    def small(n: int) -> Image.Image:
        return master.resize((n, n), Image.LANCZOS)
    small(256).save(HERE / "icon.png", optimize=True)
    small(64).save(HERE / "icon-window.png", optimize=True)
    small(48).save(HERE / "favicon.png", optimize=True)
    sizes = [16, 24, 32, 48, 64, 256]
    master.save(HERE / "icon.ico", format="ICO", sizes=[(s, s) for s in sizes])
    print("derivados:", "icon.png icon-window.png favicon.png icon.ico")


if __name__ == "__main__":
    main()
