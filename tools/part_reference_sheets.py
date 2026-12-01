"""Tile the default front, side and top renders from tools/audit_parts.py.

python3 tools/part_reference_sheets.py out/phase-e-views research/phase_e/views
"""
import argparse
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont


def sheets(source, output, ids):
    """Keep the views of one part at their shared native audit scale."""
    output.mkdir(parents=True, exist_ok=True)
    side = 150
    width, height = 3 * side, side + 43
    font = ImageFont.load_default()
    for start in range(0, len(ids), 8):
        page = Image.new("RGB", (width * 2, height * 4), (48, 51, 55))
        draw = ImageDraw.Draw(page)
        for cell, pid in enumerate(ids[start:start + 8]):
            left, top = cell % 2 * width, cell // 2 * height
            draw.text((left + 8, top + 4), pid, fill="white", font=font)
            for i, view in enumerate(("front", "side", "top")):
                with Image.open(source / pid / f"{view}.png") as im:
                    tile = im.convert("RGBA")
                    tile.thumbnail((side, side))
                    page.paste(tile, (left + side * i, top + 19), tile)
                draw.text((left + side * i + 8, top + side + 22), view, fill="#c2c8cb", font=font)
        page.save(output / f"{start // 8 + 1:02}.jpg", quality=88)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    ids = sorted(p.stem for p in (root / "globberator/data/parts").glob("*.json"))
    sheets(args.source, args.output, ids)
