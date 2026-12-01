"""Assemble the mounted pose review sheets from tests/phase_e_pose.py output."""
import argparse
import json
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont


FAMILIES = {
    "legs": ["leg_plantigrade", "leg_digitigrade", "leg_bird", "leg_jumping", "leg_sprawling", "leg_arthropod"],
    "arms": ["arm_grasping", "arm_hydrostatic", "pincer_limb"],
    "wings": ["wing_feathered", "bat_flight_wing", "avian_swim_flipper"],
    "tails": ["tail_flexible", "tail_segmented", "seahorse_grasping_tail"],
}


def sheet(source, path, families, shots):
    width, height = 220, 224
    image = Image.new("RGB", (len(shots) * width, len(families) * height + 31), (40, 42, 45))
    draw = ImageDraw.Draw(image)
    font = ImageFont.truetype("DejaVuSans.ttf", 16)
    for column, shot in enumerate(shots):
        label = shot.replace("_", " · ").capitalize().replace("Stowed", "Joint stow")
        draw.text((8 + column * width, 5), label, fill="white", font=font)
    for row, part in enumerate(families):
        y = row * height + 31
        draw.text((12, y), part.replace("_", " "), fill="white", font=font)
        for column, shot in enumerate(shots):
            with Image.open(source / f"{part}_{shot}.png") as panel:
                panel.thumbnail((198, 198))
                image.paste(panel, (column * width + 11, y + 25))
    image.save(path, quality=89, optimize=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    args.destination.mkdir(parents=True, exist_ok=True)
    records = {}
    for name, parts in FAMILIES.items():
        states = ["rest"] if name == "tails" else ["rest", "stowed"]
        views = ["front", "side"] if name == "legs" else ["front", "side", "top"]
        sheet(args.source, args.destination / f"{name}.jpg", parts,
              [f"{state}_{view}" for state in states for view in views])
        for part in parts:
            records[part] = json.loads((args.source / f"{part}.json").read_text())
    sheet(args.source, args.destination / "grounded_wings.jpg", FAMILIES["wings"][:2],
          ["rest_front", "rest_top", "grounded_front", "grounded_side", "grounded_top"])
    (args.destination / "measurements.json").write_text(json.dumps(records, indent=2) + "\n")


if __name__ == "__main__":
    main()
