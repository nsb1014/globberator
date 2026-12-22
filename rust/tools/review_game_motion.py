"""Build selected game GLBs and make contact sheets from reimported poses."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

from PIL import Image, ImageDraw

from native_export_sweep import fixture as native_fixture
from verify_walks import fixture as walk_fixture


RUST = Path(__file__).resolve().parents[1]
FRAMES = 8
CASES = {
    "six-leg": ("walk", ("side", "three_quarter")),
    "moth": ("wingbeat", ("front", "top", "three_quarter")),
    "ray": ("pelagic_cruise", ("front", "top", "three_quarter")),
    "bell": ("pulse", ("side", "three_quarter")),
    "pincer": ("grasp", ("top", "three_quarter", "joint:sample_jaw_R")),
}
PANEL_SIZES = {"pincer": (320, 150), "moth": (210, 210)}
VIEW_NAMES = {"three_quarter": "oblique", "joint:sample_jaw_R": "right jaw"}


def run(binary, *args):
    return json.loads(subprocess.check_output(
        [binary, *args], env=dict(os.environ, RAYON_NUM_THREADS="1"),
    ))


def recipe_for(name, template):
    if name == "six-leg":
        recipe = walk_fixture(template, 3)
        recipe["motion"]["wholeBody"] = True
    elif name == "bell":
        recipe, _ = native_fixture(json.loads(template.read_text()), "bell_radial",
                                   "core", {"lobes": 8, "dome": 0.45})
        recipe["limbs"] = [{
            "uid": "attachment", "role": "arm", "mount": {"socket": "rim_1"},
            "segments": [[0.1, -0.02, 0.03]], "radii": [0.035, 0.023], "mirror": True,
        }]
    elif name == "pincer":
        recipe, _ = native_fixture(json.loads(template.read_text()), "pincer_limb",
                                   "limb", {"asymmetry": 0.8})
    else:
        recipe = json.loads((RUST / "examples" / name / "recipe.json").read_text())
    return recipe


def make_sheet(name, clip, views, poses, duration, out, size):
    width, height = size
    columns = (FRAMES + 2) // 2
    title_height, cell_height = 28, height + 20
    sheet = Image.new("RGB", (columns * width, title_height + 2 * len(views) * cell_height),
                      "#242629")
    draw = ImageDraw.Draw(sheet)
    draw.text((7, 7), f"{name} | {clip} | game GLB / LOD0 | {duration:.3f} s", fill="white")
    labels = ["rest"] + [f"{i}/{FRAMES} ({duration * i / FRAMES:.3f} s)" for i in range(FRAMES)]
    for view_index, view in enumerate(views):
        files = [f"{view}.png"] + [f"{view}_{clip}_{i:02}.png" for i in range(FRAMES)]
        name_for_view = VIEW_NAMES.get(view, view)
        for index, (file, label) in enumerate(zip(files, labels)):
            x = index % columns * width
            y = title_height + (2 * view_index + index // columns) * cell_height
            draw.text((x + 7, y + 4), f"{name_for_view} / {label}", fill="white")
            with Image.open(poses / file) as frame:
                sheet.paste(frame, (x, y + 20))
    sheet.save(out, optimize=True)


def review(binary, name, template, out, video):
    clip, views = CASES[name]
    work = out / name
    work.mkdir()
    recipe = recipe_for(name, template)
    path = work / "recipe.json"
    path.write_text(json.dumps(recipe, indent=2) + "\n")
    report = run(binary, "build", path, "--out", work, "--texture", "256", "--ao-rays", "8")
    glb = Path(report["glb"])
    data = glb.read_bytes()
    document = json.loads(data[20:20 + int.from_bytes(data[12:16], "little")])
    animations = {entry["name"]: entry for entry in document.get("animations", [])}
    if set(animations) != set(recipe["expectations"]["clips"]):
        raise RuntimeError(f"{name} has unexpected reimport clip set: {list(animations)}")
    if report["validation"]["errors"] != 0:
        raise RuntimeError(f"{name} failed build validation: {report['validation']}")
    animation = animations[clip]
    duration = max(document["accessors"][sampler["input"]]["max"][0]
                   for sampler in animation["samplers"])
    looping = animation["extras"]["globberator"]["loop"]
    poses = work / "poses"
    # Fit the pincer reach horizontally and the moth's upstroke vertically.
    width, height = PANEL_SIZES.get(name, (236, 168))
    render_args = ("--glb", glb, "--out", poses, "--views", ",".join(views),
                   "--size", f"{width}x{height}")
    run(binary, "render", *render_args)
    run(binary, "render", *render_args, "--clip", clip, "--frames", str(FRAMES))
    make_sheet(name, clip, views, poses, duration, out / f"visual-{name}.png", (width, height))
    result = {
        "asset": name,
        "reviewedClip": clip,
        "clipDurationS": duration,
        "loop": looping,
        "clips": list(animations),
        "views": list(views),
        "panelSize": [width, height],
        "samplePhases": [i / FRAMES for i in range(FRAMES)],
        "trianglesByLod": report["lods"],
        "validation": report["validation"],
        "recipeSha256": hashlib.sha256(path.read_bytes()).hexdigest(),
        "glbSha256": hashlib.sha256(data).hexdigest(),
    }
    if video:
        video_file = work / f"{clip}.mp4"
        repeats = 2 if looping else 1
        video_size = "480x480" if name == "moth" else "640x360"
        playback = run(binary, "video", "--glb", glb, "--out", video_file,
                       "--clips", clip, "--view", views[0], "--size", video_size,
                       "--fps", "30", "--seconds", str(duration * repeats))
        subprocess.run(["ffmpeg", "-v", "error", "-xerror", "-i", video_file,
                        "-f", "null", "-"], check=True)
        result["playback"] = {"view": views[0], "fps": 30, "frames": playback["frames"]}
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path, help="a fresh output directory")
    parser.add_argument("--case", choices=CASES, action="append")
    parser.add_argument("--video", action="store_true", help="also render 30 fps playback")
    args = parser.parse_args()
    binary, out = args.binary.resolve(), args.out.resolve()
    out.mkdir(parents=True)
    template = out / "template.json"
    legacy = Path(__file__).resolve().parents[1] / "crates/gb-tools/tests/fixtures/legacy/quadruped.recipe.json"
    template.write_text(legacy.read_text())
    with (out / "visual-results.jsonl").open("w") as ledger:
        for name in args.case or CASES:
            result = json.dumps(review(binary, name, template, out, args.video), sort_keys=True)
            print(result, file=ledger, flush=True)
            print(result, flush=True)


if __name__ == "__main__":
    main()
