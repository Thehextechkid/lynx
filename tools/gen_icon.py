"""Generate Lynx app icons: a sharp, chamfered 'L' in Plex gold on a dark tile.

Run from the project root:  py tools/gen_icon.py
Outputs assets/lynx.ico and assets/lynx-256.png.
"""

from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
ASSETS.mkdir(exist_ok=True)

GOLD = (229, 160, 13, 255)    # #E5A00D - Plex logo gold
BG = (11, 14, 18, 255)        # #0B0E12 - app background
BORDER = (35, 42, 54, 255)    # #232A36 - app border

BASE = 256
SS = 4                        # supersample for clean antialiasing
S = BASE * SS

img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
draw = ImageDraw.Draw(img)

# Dark rounded-square tile.
draw.rounded_rectangle(
    [0, 0, S - 1, S - 1],
    radius=52 * SS,
    fill=BG,
    outline=BORDER,
    width=2 * SS,
)

# Sharp, chamfered "L" (coordinates in 256-space).
points = [
    (108, 50),   # top edge, after the top-left chamfer
    (146, 50),   # top-right of the stem
    (146, 142),  # inner corner
    (202, 142),  # foot top-right
    (202, 168),  # foot right, before the bottom-right chamfer
    (176, 196),  # bottom-right chamfer
    (82, 196),   # bottom-left
    (82, 74),    # left edge, before the top-left chamfer
]
draw.polygon([(x * SS, y * SS) for x, y in points], fill=GOLD)

icon = img.resize((BASE, BASE), Image.LANCZOS)
icon.save(ASSETS / "lynx-256.png")
icon.save(
    ASSETS / "lynx.ico",
    sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    bitmap_format="bmp",
)

print("wrote", ASSETS / "lynx-256.png")
print("wrote", ASSETS / "lynx.ico")
