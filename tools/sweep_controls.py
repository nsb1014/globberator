"""Render every control of a part at its minimum, default and maximum.

blender -b --python-exit-code 1 -P tools/sweep_controls.py -- [PART_ID ...] [--shard I/N] [--extra-views top,bottom] --out out/part-sweeps

Writes OUT/<part>/<control>.png: two rows (three-quarter and front views) by three
columns (min, default, max), framed on all three builds at one scale so size changes
show. Also writes OUT/<part>/default.png. Used to check what each control does.
Add --extra-views top,bottom for features that face up or down (pits, soles, suckers,
openings), which the three-quarter and front views can miss.
"""
import argparse
from pathlib import Path
import sys

import bpy  # noqa: F401  (provides mathutils)
from mathutils import Vector

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from PIL import Image, ImageDraw  # noqa: E402

from globberator import catalog, finish, render  # noqa: E402
from globberator.cli import library_objects, reset  # noqa: E402
from globberator.parts.research import PREVIEW_ANGLES  # noqa: E402

TILE = 300


def bounds(objects):
    lo, hi = render.bounds(objects)
    return Vector(lo), Vector(hi)


def shoot(cam, objects, lo, hi, yaw, pitch, path):
    for obj in bpy.data.objects:
        if obj.type == "MESH":
            obj.hide_render = obj not in objects
    render.frame(cam, lo, hi, yaw, pitch)
    # The framing distance shrinks with the part; keep small parts in front of the near plane.
    cam.data.clip_start = max(1e-5, .001 * (hi - lo).length)
    cam.data.clip_end = 1000.0
    cam.data.ortho_scale = (hi - lo).length * 1.02     # any view of the box fits its diagonal
    render.render(path)
    return Image.open(path).convert("RGB")


EXTRA = {"top": (0, 89), "bottom": (0, -89), "side": (90, 0), "back": (180, 0)}


def sweep(part, out, cam, extra=()):
    folder = out / part.id
    folder.mkdir(parents=True, exist_ok=True)
    angle = PREVIEW_ANGLES.get(part.id, (38, 18))
    views = (("3/4", *angle), ("front", 0, 0), *((name, *EXTRA[name]) for name in extra))
    defaults = part.defaults()
    cases = [("default", [("default", defaults)])]
    for name, (low, high, default) in part.params.items():
        cases.append((name, [(f"{name}={v:g} ({label})", {**defaults, name: v})
                             for label, v in (("min", low), ("default", default), ("max", high))]))
    for control, variants in cases:
        target = folder / f"{control}.png"
        if target.exists():
            continue
        built, lo, hi = [], None, None
        try:
            for label, params in variants:
                objects = library_objects(part, params)
                a, b = bounds(objects)
                lo = a if lo is None else Vector(map(min, lo, a))
                hi = b if hi is None else Vector(map(max, hi, b))
                built.append((label, objects))
            sheet = Image.new("RGB", (TILE * len(built), TILE * len(views)), (40, 40, 40))
            for c, (label, objects) in enumerate(built):
                for r, (view, yaw, pitch) in enumerate(views):
                    im = shoot(cam, objects, lo, hi, yaw, pitch, str(folder / "_tmp.png")).resize((TILE, TILE))
                    ImageDraw.Draw(im).text((5, 5), f"{label} | {view}", fill=(255, 255, 0))
                    sheet.paste(im, (c * TILE, r * TILE))
            sheet.save(target)
        except Exception as exc:  # record and keep going; a failing control is itself a finding
            (folder / f"{control}.error.txt").write_text(f"{type(exc).__name__}: {exc}\n")
        finally:
            for _, objects in built:
                for obj in objects:
                    finish.remove(obj)
            finish.clear_cache()
    tmp = folder / "_tmp.png"
    if tmp.exists():
        tmp.unlink()


def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    ap = argparse.ArgumentParser()
    ap.add_argument("parts", nargs="*")
    ap.add_argument("--shard", default="0/1")
    ap.add_argument("--out", default="out/part-sweeps")
    ap.add_argument("--extra-views", default="", help="comma list of top, bottom, side, back")
    a = ap.parse_args(argv)
    index, count = map(int, a.shard.split("/"))
    parts = [catalog.get(p) for p in a.parts] if a.parts else list(catalog.PARTS)
    parts = [p for i, p in enumerate(parts) if i % count == index]
    reset()
    cam = render.setup("workbench", TILE * 2)
    cam.data.type = "ORTHO"
    for i, part in enumerate(parts):
        sweep(part, Path(a.out), cam, [v for v in a.extra_views.split(",") if v])
        print(f"[{index}] {i + 1}/{len(parts)} {part.id}", flush=True)


if __name__ == "__main__":
    main()
