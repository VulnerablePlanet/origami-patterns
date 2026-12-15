#!/usr/bin/env python3
"""Regenera los iconos de la aplicacion.

Uso, desde la raiz del repositorio (requiere Pillow, numpy y scipy):

    python packaging/icons/make-icons.py                 # deriva todo desde logo.png
    python packaging/icons/make-icons.py <original.jpg>  # ademas rehace logo.png desde el original

`logo.png` es el MAESTRO versionado: una baldosa de 1024x1024 (el degradado naranja-rojo con la
grulla de papel y los bordes redondeados, transparente fuera de las esquinas). De el salen, de
forma reproducible y sin red:

    icon.png        256x256  cargo-packager (AppImage/.desktop) y plan de linux_integration.rs
    icon-window.png  64x64   icono de ventana en runtime (client/src/window_icon.rs)
    icon.ico        16,24,32,48,64,256  instalador NSIS y recurso del .exe (client/build.rs)
    favicon.png      48x48   web (client/favicon.png, lo copia Trunk)

El grabado fino de la grulla se vuelve ruido gris por debajo de 64 px, asi que los tamanos de
16 a 48 se hacen desde una version SIMPLIFICADA (marfil liso con sombreado suave y contorno
negro firme); 64 y 256 conservan el detalle. El original no se versiona (es un JPEG con bandas
y bloques): al regenerar el maestro se alisa el degradado ajustando un polinomio al fondo.
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage

HERE = Path(__file__).resolve().parent
MASTER = HERE / "logo.png"
SIZE = 1024
RADIUS = 0.20          # radio de las esquinas, fraccion del lado
CROP = 0.88            # la grulla ocupa mas de la baldosa que en el original (recorte mas cerrado)
SMALL = (16, 24, 32, 48)


def _crane_mask(rgb: np.ndarray) -> np.ndarray:
    """Grulla = lo que NO es naranja: marfil (poco saturado) o contorno (oscuro)."""
    f = rgb.astype(np.float32) / 255.0
    mx, mn = f.max(axis=2), f.min(axis=2)
    sat = (mx - mn) / np.maximum(mx, 1e-3)
    m = (sat < 0.38) | (mx < 0.30)
    m = ndimage.binary_opening(m, iterations=2)          # quita motas del fondo
    lab, n = ndimage.label(m)
    if n:
        sizes = ndimage.sum(m, lab, range(1, n + 1))
        m = lab == (1 + int(np.argmax(sizes)))           # solo la grulla
    return ndimage.binary_fill_holes(m)


def _poly_background(rgb: np.ndarray, bg: np.ndarray) -> np.ndarray:
    """Degradado liso: polinomio de grado 3 en (x, y) ajustado por canal a los pixeles de fondo."""
    h, w, _ = rgb.shape
    ys, xs = np.mgrid[0:h, 0:w].astype(np.float64)
    xs, ys = xs / w, ys / h
    terms = [xs**i * ys**j for i in range(4) for j in range(4 - i)]
    a = np.stack([t[bg] for t in terms], axis=1)
    sel = np.random.default_rng(0).choice(a.shape[0], size=min(60000, a.shape[0]), replace=False)
    out = np.empty(rgb.shape, np.float32)
    for c in range(3):
        coef, *_ = np.linalg.lstsq(a[sel], rgb[..., c][bg][sel].astype(np.float64), rcond=None)
        out[..., c] = sum(k * t for k, t in zip(coef, terms))
    return np.clip(out, 0, 255)


def _rounded_alpha(size: int) -> np.ndarray:
    """Alfa de un cuadrado de esquinas redondeadas, suavizado por sobremuestreo x4."""
    ss = 4
    n = size * ss
    r = RADIUS * n
    ys, xs = np.mgrid[0:n, 0:n].astype(np.float32) + 0.5
    cx = np.clip(xs, r, n - r)
    cy = np.clip(ys, r, n - r)
    inside = (xs - cx) ** 2 + (ys - cy) ** 2 <= r * r
    a = inside.reshape(size, ss, size, ss).mean(axis=(1, 3))
    return a.astype(np.float32)


def build_master(src_path: str) -> Image.Image:
    src = np.asarray(Image.open(src_path).convert("RGB"))
    crane = _crane_mask(src)
    ys, xs = np.nonzero(crane)
    cy, cx = (ys.min() + ys.max()) / 2, (xs.min() + xs.max()) / 2
    w = max(xs.max() - xs.min(), ys.max() - ys.min())
    side = w / CROP
    # Fondo liso: el degradado del original ajustado solo a los pixeles lejos de la grulla.
    far = ~ndimage.binary_dilation(crane, iterations=12)
    grad = _poly_background(src, far)
    # Cerca de la grulla se conserva el original (borde antialias); el resto, el degradado liso.
    keep = ndimage.gaussian_filter(ndimage.binary_dilation(crane, iterations=3).astype(np.float32), 1.5)
    clean = src * keep[..., None] + grad * (1 - keep[..., None])
    img = Image.fromarray(np.clip(clean, 0, 255).astype(np.uint8))
    box = (cx - side / 2, cy - side / 2, cx + side / 2, cy + side / 2)
    img = img.resize((SIZE, SIZE), Image.LANCZOS, box=box)
    return _with_alpha(img)


def _with_alpha(rgb_img: Image.Image) -> Image.Image:
    rgba = np.dstack([np.asarray(rgb_img.convert("RGB")), (_rounded_alpha(SIZE) * 255).round()])
    return Image.fromarray(rgba.astype(np.uint8), "RGBA")


def simplify(master: Image.Image) -> Image.Image:
    """Version para 16-48 px: marfil liso con sombreado suave y contorno negro firme."""
    rgb = np.asarray(master.convert("RGB")).astype(np.float32)
    crane = _crane_mask(rgb.astype(np.uint8))
    lum = rgb @ np.array([0.299, 0.587, 0.114], np.float32)
    dark = (lum < 95) & crane
    # El contorno y los pliegues gruesos aguantan una apertura; el grabado fino (1-2 px) no.
    line = ndimage.binary_opening(dark, structure=np.ones((3, 3)), iterations=2)
    line = ndimage.binary_dilation(line, iterations=2)  # un poco mas grueso: sobrevive a reducir
    ivory = crane & ~dark
    # Sombreado: lo marfil, difuminado con convolucion normalizada (sin arrastrar negro ni naranja).
    wgt = ndimage.gaussian_filter(ivory.astype(np.float32), 9)
    shade = np.stack([ndimage.gaussian_filter(rgb[..., c] * ivory, 9) for c in range(3)], axis=2)
    shade = shade / np.maximum(wgt[..., None], 1e-3)
    shade = np.clip(shade * 1.06 + 4, 0, 255)           # el grabado oscurece: se recupera el marfil
    out = rgb.copy()
    body = crane & ~line
    out[body] = shade[body]
    out[line] = (20, 14, 14)
    soft = ndimage.gaussian_filter(out, (0.8, 0.8, 0))   # suaviza los bordes duros de la mascara
    out = np.where(crane[..., None] | ndimage.binary_dilation(line, iterations=2)[..., None], soft, rgb)
    return _with_alpha(Image.fromarray(np.clip(out, 0, 255).astype(np.uint8)))


def write_ico(path: Path, images: list) -> None:
    """.ico con una entrada PNG por tamano (Pillow ignora `append_images` y re-escala una sola)."""
    import io
    import struct

    blobs = []
    for im in images:
        buf = io.BytesIO()
        im.save(buf, format="PNG", optimize=True)
        blobs.append(buf.getvalue())
    out = bytearray(struct.pack("<HHH", 0, 1, len(images)))
    offset = 6 + 16 * len(images)
    for im, blob in zip(images, blobs):
        w = im.width % 256  # 256 se escribe como 0
        out += struct.pack("<BBBBHHII", w, w, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
    for blob in blobs:
        out += blob
    path.write_bytes(bytes(out))


def main() -> None:
    if len(sys.argv) > 1:
        build_master(sys.argv[1]).save(MASTER, optimize=True)
        print("maestro:", MASTER)
    master = Image.open(MASTER).convert("RGBA")
    simple = simplify(master)

    def pick(n: int) -> Image.Image:
        return (simple if n <= max(SMALL) else master).resize((n, n), Image.LANCZOS)

    pick(256).save(HERE / "icon.png", optimize=True)
    pick(64).save(HERE / "icon-window.png", optimize=True)
    pick(48).save(HERE / "favicon.png", optimize=True)
    sizes = [16, 24, 32, 48, 64, 256]
    write_ico(HERE / "icon.ico", [pick(n) for n in sizes])
    print("derivados: icon.png icon-window.png favicon.png icon.ico")


if __name__ == "__main__":
    main()
