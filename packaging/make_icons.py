"""Genera los iconos de la app a partir de branding/Cuikani-logo.png.

Uso (desde la raíz del repo, necesita Pillow):
    python packaging/make_icons.py

Las esquinas blancas del logo se vuelven transparentes y se escriben en app/assets/:
icon-256.png (ventana y cabecera), cuikani.ico (Windows), cuikani.icns (macOS)
y cuikani.png (Linux).
"""
from collections import deque
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "branding" / "Cuikani-logo.png"
OUT = ROOT / "app" / "assets"


def clear_corners(im: Image.Image) -> Image.Image:
    """Flood-fill the near-white background from the four corners and make it
    transparent, with a soft alpha on the light anti-aliased edge."""
    im = im.convert("RGBA")
    w, h = im.size
    px = im.load()
    seen = bytearray(w * h)
    q = deque([(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)])
    while q:
        x, y = q.popleft()
        if not (0 <= x < w and 0 <= y < h) or seen[y * w + x]:
            continue
        r, g, b, _ = px[x, y]
        m = min(r, g, b)
        if m < 200:
            continue
        seen[y * w + x] = 1
        px[x, y] = (r, g, b, 0 if m >= 245 else int(255 * (245 - m) / 45))
        q.extend(((x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)))
    return im


def main() -> None:
    im = clear_corners(Image.open(SRC))
    OUT.mkdir(parents=True, exist_ok=True)
    im.resize((256, 256), Image.LANCZOS).save(OUT / "icon-256.png", optimize=True)
    im.resize((512, 512), Image.LANCZOS).save(OUT / "cuikani.png", optimize=True)
    im.save(OUT / "cuikani.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])
    im.save(OUT / "cuikani.icns")
    print(f"Iconos generados en {OUT}")


if __name__ == "__main__":
    main()
