"""Draws MiniBoard's icon: a 3x3 keypad, its keys shading from blue to pink.

Each size is drawn on its own, with the keys snapped to whole pixels at small sizes,
so the grid stays sharp in the taskbar. Needs Pillow: python make_icon.py
"""

from pathlib import Path

from PIL import Image, ImageDraw

SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
SUPERSAMPLE = 8
TILE = (32, 32, 38, 255)
# Each icon's keys shade from the first colour (top left) to the second (bottom right).
ICONS = {
    "miniboard": ((0, 110, 255), (255, 40, 160)),
}


def mix(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b)) + (255,)


def draw(size, start, end):
    gap = max(1, round(size * 0.06))
    min_pad = max(1, round(size * 0.08))
    key = (size - 2 * gap - 2 * min_pad) // 3
    pad = (size - 3 * key - 2 * gap) / 2

    s = SUPERSAMPLE
    image = Image.new("RGBA", (size * s, size * s), (0, 0, 0, 0))
    canvas = ImageDraw.Draw(image)
    # The dark tile only shows at larger sizes; at 16-24 px the keys fill the icon.
    if size >= 32:
        canvas.rounded_rectangle((0, 0, size * s - 1, size * s - 1), radius=size * s * 0.2, fill=TILE)
    for row in range(3):
        for col in range(3):
            x = (pad + col * (key + gap)) * s
            y = (pad + row * (key + gap)) * s
            color = mix(start, end, (row + col) / 4)
            canvas.rounded_rectangle(
                (x, y, x + key * s - 1, y + key * s - 1), radius=key * s * 0.22, fill=color
            )
    return image.resize((size, size), Image.LANCZOS)


def main():
    here = Path(__file__).parent
    for name, (start, end) in ICONS.items():
        images = [draw(size, start, end) for size in SIZES]
        out = here / f"{name}.ico"
        images[-1].save(out, sizes=[(s, s) for s in SIZES], append_images=images[:-1])
        # Raw pixels for the window icon, so the program needs no image decoder.
        (here / f"{name}-64.rgba").write_bytes(draw(64, start, end).tobytes())
        print(f"wrote {out}")


if __name__ == "__main__":
    main()
