"""Regenerate ``assets/logo.ico`` from ``assets/logo.svg``.

Developer-only; CI never runs this. Use a Python environment with CairoSVG and
Pillow where CairoSVG can load cairo::

    python tools/generate_logo_ico.py

Renders the 16, 20, 24, 32, 40, 48, 64, 128 and 256 px Windows icon frames,
packs sizes below 256 as 32-bit DIB entries and 256 as PNG, and refuses to
write unless every frame has centered white "Be" ink.
"""

from __future__ import annotations

import io
import struct
from pathlib import Path

import cairosvg
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
SVG_PATH = ROOT / "assets" / "logo.svg"
ICO_PATH = ROOT / "assets" / "logo.ico"
SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)
WHITE_THRESHOLD = 128


def validate_frame(image: Image.Image, size: int) -> None:
    """Assert the rendered frame has centered white ink."""
    pixels = image.load()
    xs: list[int] = []
    ys: list[int] = []
    for y in range(size):
        for x in range(size):
            red, green, blue, alpha = pixels[x, y]
            if alpha == 255 and min(red, green, blue) >= WHITE_THRESHOLD:
                xs.append(x)
                ys.append(y)
    assert xs, f"{size}px frame has no white ink"
    center_x = (min(xs) + max(xs) + 1) / 2
    center_y = (min(ys) + max(ys) + 1) / 2
    assert abs(center_x - size / 2) <= 1, f"{size}px ink is off-centre horizontally"
    assert abs(center_y - size / 2) <= 1, f"{size}px ink is off-centre vertically"


def dib_bytes(image: Image.Image) -> bytes:
    """Encode a square RGBA image as a 32-bit bottom-up DIB with an empty AND mask."""
    size = image.width
    pixels = image.load()
    xor = bytearray()
    for y in range(size - 1, -1, -1):
        for x in range(size):
            red, green, blue, alpha = pixels[x, y]
            xor.extend((blue, green, red, alpha))
    mask_row_bytes = ((size + 31) // 32) * 4
    and_mask = bytes(mask_row_bytes * size)
    header = struct.pack(
        "<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, len(xor), 0, 0, 0, 0
    )
    return header + xor + and_mask


def main() -> None:
    svg = SVG_PATH.read_bytes()
    frames = []
    for size in SIZES:
        png = cairosvg.svg2png(bytestring=svg, output_width=size, output_height=size)
        image = Image.open(io.BytesIO(png)).convert("RGBA")
        assert image.size == (size, size), (size, image.size)
        validate_frame(image, size)
        frames.append((size, image, png))

    blobs = [
        png if size == 256 else dib_bytes(image) for size, image, png in frames
    ]
    offset = 6 + 16 * len(frames)
    out = bytearray(struct.pack("<HHH", 0, 1, len(frames)))
    for (size, _, _), blob in zip(frames, blobs):
        dimension = 0 if size == 256 else size
        out += struct.pack(
            "<BBBBHHII", dimension, dimension, 0, 0, 1, 32, len(blob), offset
        )
        offset += len(blob)
    for blob in blobs:
        out += blob
    ICO_PATH.write_bytes(out)
    print(f"wrote {ICO_PATH} ({len(out)} bytes)")


if __name__ == "__main__":
    main()
