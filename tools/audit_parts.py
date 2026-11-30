"""Collect standard isolated evidence for a batch of Phase A part audits.

blender -b --python-exit-code 1 -P tools/audit_parts.py -- [PART_ID ...] --out DIR

Each part gets front, side, and top orthographic renders and a measurements
file. Joint metrics describe the preset chain. Mesh bounds describe the built
surface. Specific anatomical landmarks and mounted checks need their own evidence.
"""

import argparse
import json
import math
from pathlib import Path
import sys

from mathutils import Vector

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from globberator import catalog, finish, render  # noqa: E402
from globberator.cli import library_objects, reset  # noqa: E402


VIEWS = {"front": (0, 0), "side": (90, 0), "top": (0, 90)}


def recipe_point(point):
    """Convert Blender's Z-up bounds to the library's Y-up coordinates."""
    return [point.x, point.z, -point.y]


def collect(part, folder, camera):
    params = part.defaults()
    objects = library_objects(part, params)
    try:
        low, high = render.bounds(objects)
        a, b = recipe_point(low), recipe_point(high)
        report = {
            "id": part.id,
            "attachment": part.attach,
            "default_controls": params,
            "mesh_bounds": {"min": [min(x, y) for x, y in zip(a, b)],
                            "max": [max(x, y) for x, y in zip(a, b)]},
        }
        if part.preset:
            segments = [Vector(v) for v in part.preset(params)["segments"]]
            report["preset_chain"] = {
                "segments": [list(v) for v in segments],
                "span_lengths": [v.length for v in segments],
                "interior_angles_deg": [math.degrees(a.angle(-b)) if a.length and b.length else None
                                        for a, b in zip(segments, segments[1:])],
            }
        extent = (high - low).length
        camera.data.type = "ORTHO"
        camera.data.clip_start = max(1e-5, .001 * extent)
        camera.data.ortho_scale = max(extent * 1.04, .001)
        for view, (yaw, pitch) in VIEWS.items():
            render.frame(camera, low, high, yaw, pitch)
            render.render(str(folder / f"{view}.png"), transparent=True)
        (folder / "measurements.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    finally:
        for obj in objects:
            finish.remove(obj)
        finish.clear_cache()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("parts", nargs="*")
    parser.add_argument("--kind", choices=("limb", "tip", "surface", "core"))
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--size", type=int, default=360)
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else [])

    parts = catalog.PARTS if not args.parts else [catalog.get(pid) for pid in args.parts]
    if None in parts:
        parser.error("unknown part: " + ", ".join(pid for pid in args.parts if catalog.get(pid) is None))
    parts = sorted((part for part in parts if args.kind is None or part.attach == args.kind), key=lambda part: part.id)
    if not parts:
        parser.error("no parts match the selection")

    reset()
    camera = render.setup("workbench", args.size)
    failures = []
    for part in parts:
        folder = args.out / part.id
        folder.mkdir(parents=True, exist_ok=True)
        try:
            collect(part, folder, camera)
        except Exception as error:
            failures.append(part.id)
            (folder / "audit-error.txt").write_text(f"{type(error).__name__}: {error}\n", encoding="utf-8")
            reset()
            camera = render.setup("workbench", args.size)
        else:
            (folder / "audit-error.txt").unlink(missing_ok=True)
            print(f"Collected build evidence for {part.id}", flush=True)
    if failures:
        raise RuntimeError("Could not collect evidence for: " + ", ".join(failures))


if __name__ == "__main__":
    main()
