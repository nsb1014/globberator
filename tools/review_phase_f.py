"""Render Phase F motion sheets and optionally check the baked gait through GLB.

blender -b -t 2 --python-exit-code 1 -P tools/review_phase_f.py -- --check-glb
"""
import argparse
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

import bpy
from mathutils import Vector
import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy.spatial import cKDTree

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

from globberator import baker, export, render
from globberator.animator import Animator
from globberator.cli import build, objs, reset
from tests import phase_f_bipeds, phase_f_parts, rigs

GAITS = (*phase_f_bipeds.VARIANTS, "knuckle_walk")
CASES = (*phase_f_parts.CASES, *GAITS)
SIZE = 228
INK = "#e1e4e6"
PAPER = "#23282d"
TITLES = {"elbow": "Elbow flexion", "foot_roll": "Plantigrade foot roll",
          "claw_grip": "Pincer closure", "wing_fold": "Feathered wing fold",
          "armless": "Run  /  armless", "conventional": "Run  /  conventional arms",
          "remounted": "Run  /  remounted arms", "knuckle_walk": "Knuckle walk"}


def setup_case(case):
    if case in phase_f_parts.CASES:
        fixture = phase_f_parts.build_fixture(case)
        return fixture["result"], fixture["objects"], lambda phase: phase_f_parts.pose_fixture(fixture, phase)
    reset()
    clip = "walk" if case == "knuckle_walk" else "run"
    source = rigs.knuckle_walker() if case == "knuckle_walk" else phase_f_bipeds.recipe(case)
    result = build(source, "preview")
    arm = result["armature"]
    baker.bake_all(arm, [clip])
    track = arm.animation_data.nla_tracks[clip]
    track.mute = False
    strip = track.strips[0]

    def pose(phase):
        number = strip.frame_start + phase * (strip.frame_end - strip.frame_start)
        bpy.context.scene.frame_set(int(number), subframe=number % 1)
    return result, objs(result), pose


def phase_samples(case):
    if case == "foot_roll":
        return (0, .12, .5, .88, 1)
    if case in phase_f_bipeds.VARIANTS:
        # Each half-stride shows support, push-off and the flight interval.
        return tuple(i / 48 for i in (8, 16, 22, 32, 40, 46))
    if case in GAITS:
        return tuple(i / 6 for i in range(6))
    return (0, .25, .5, .75, 1)


def frame_motion(cam, points, yaw, pitch):
    lo, hi = points.min(axis=0), points.max(axis=0)
    render.frame(cam, Vector(lo), Vector(hi), yaw, pitch)
    cam.data.type = "ORTHO"
    cam.data.clip_start = max(.0001, .001 * np.linalg.norm(hi - lo))
    basis = np.array(cam.rotation_euler.to_matrix())
    projected = points @ basis
    low, high = projected.min(axis=0), projected.max(axis=0)
    center = np.array(cam.location) @ basis
    center[:2] = (low[:2] + high[:2]) / 2
    cam.location = Vector(basis @ center)
    cam.data.ortho_scale = max((high - low)[:2]) * 1.17


def font(size):
    try:
        return ImageFont.truetype("DejaVuSans.ttf", size)
    except OSError:
        return ImageFont.load_default()


def sheet(case, result, objects, pose, folder):
    phases = phase_samples(case)
    biped = case in phase_f_bipeds.VARIANTS
    foot_clearance = []
    if biped:
        anim = Animator(result["rig"])
        feet = np.concatenate([phase_f_bipeds.owner_indices(result, leg["l"], -1) for leg in anim.legs])
    if case == "foot_roll":
        floor_height = phase_f_parts.coordinates(objects[0])[:, 2].min()
    clouds = []
    for phase in phases:
        pose(phase)
        for obj in objects:
            surface = phase_f_parts.coordinates(obj)
            clouds.append(surface)
            if biped and obj == result["parts"]:
                foot_clearance.append(surface[feet, 2].min() / anim.leg_len)
    points = np.concatenate(clouds)
    if case == "foot_roll" or case in GAITS:
        ground = render.floor()
        ground.location.z = float(floor_height) if case == "foot_roll" else 0
    cam = render.setup("workbench", SIZE)
    scene = bpy.context.scene
    scene.display.render_aa = "FXAA"
    scene.display.shading.background_type = "WORLD"
    if scene.world is None:
        scene.world = bpy.data.worlds.new("Review background")
    scene.world.color = (.025, .03, .036)
    views = [("Side", 90, 0 if biped else 2), ("Oblique", 38, 24)]
    if case == "wing_fold":
        views.append(("Mounted wing  /  high oblique", 55, 45))
    width = len(phases) * (SIZE + 2) - 2
    height = 62 + len(views) * (SIZE + 26) + (116 if biped else 0)
    canvas = Image.new("RGB", (width, height), PAPER)
    draw = ImageDraw.Draw(canvas)
    draw.text((12, 5), TITLES[case], font=font(24), fill=INK)
    with TemporaryDirectory() as temp:
        for row, (name, yaw, pitch) in enumerate(views):
            if case == "wing_fold" and row == 2:
                skin = result["skin"]
                skin.hide_render = False
                skin.hide_set(False)
                bpy.context.view_layer.update()
                points = np.concatenate((points, phase_f_parts.coordinates(skin)))
            frame_motion(cam, points, yaw, pitch)
            top = 54 + row * (SIZE + 26 + (116 if biped else 0))
            detail = biped and row == 0
            scene.render.resolution_percentage = 200 if detail else 100
            if detail:
                ground_y = int(2 * SIZE * (.5 + cam.location.z / cam.data.ortho_scale))
                detail_top = top + SIZE + 25
                draw.text((12, detail_top - 20), "Feet at 2×  /  ground line", font=font(14), fill=INK)
            draw.text((12, top - 19), name, font=font(14), fill=INK)
            for column, phase in enumerate(phases):
                pose(phase)
                path = str(Path(temp) / "frame.png")
                render.render(path)
                x = column * (SIZE + 2)
                with Image.open(path) as tile:
                    tile = tile.convert("RGB")
                    if detail:
                        ImageDraw.Draw(tile).line((0, ground_y, tile.width, ground_y), fill="#a4aaa9", width=2)
                        left = (tile.width - SIZE) // 2
                        crop = tile.crop((left, ground_y - 68, left + SIZE, ground_y + 18))
                        canvas.paste(crop, (x, detail_top))
                    canvas.paste(tile.resize((SIZE, SIZE), Image.Resampling.LANCZOS), (x, top))
                if row == len(views) - 1:
                    label = f"{phase:.0%} " + ("stride" if case in GAITS else "motion")
                    if biped and foot_clearance[column] > phase_f_bipeds.MIN_FLIGHT_HEIGHT:
                        label = f"{phase:.0%}  ·  Flight ({foot_clearance[column]:.1%} leg length)"
                    draw.text((x + SIZE / 2, top + SIZE + 5), label, anchor="mt", font=font(13 if biped else 15), fill=INK)
    folder.mkdir(parents=True, exist_ok=True)
    canvas.save(folder / f"{case}.webp", quality=90, method=5)


def bind_positions(obj):
    return np.array([obj.matrix_world @ vertex.co for vertex in obj.data.vertices])


def check_glb(result, objects, pose):
    """Match vertices in bind space so a slipping toe cannot match its neighbor."""
    arm = result["armature"]
    track = arm.animation_data.nla_tracks[0]
    strip = track.strips[0]
    frame_count = round(strip.frame_end - strip.frame_start)
    clip = track.name
    leg_length = Animator(result["rig"]).leg_len
    rest = {obj.name: bind_positions(obj) for obj in objects}
    materials = {obj.name: {mat.name for mat in obj.data.materials} for obj in objects}
    owners = {obj.name: [obj.vertex_groups[max(v.groups, key=lambda g: g.weight).group].name
                         for v in obj.data.vertices] for obj in objects}
    # Include the quarter frames around each baked pose, where Blender and
    # glTF interpolation can take different paths through the same keys.
    reference = []
    for quarter in range(frame_count * 4 + 1):
        pose(quarter / (frame_count * 4))
        reference.append({obj.name: phase_f_parts.coordinates(obj) for obj in objects})
    travel = max(np.linalg.norm(frame[name] - first, axis=1).max()
                 for frame in reference for name, first in reference[0].items())
    if travel < .01:
        raise ValueError(f"Source gait vertices moved only {travel:.6f} m")
    pose(0)
    with TemporaryDirectory() as temp:
        path = str(Path(temp) / "motion.glb")
        export.export(result, path)
        reset()
        bpy.context.scene.render.fps = baker.FPS
        if "FINISHED" not in bpy.ops.import_scene.gltf(filepath=path):
            raise RuntimeError("GLB import failed")
    arm = next(obj for obj in bpy.context.scene.objects if obj.type == "ARMATURE")
    track = arm.animation_data.nla_tracks[clip]
    track.mute = False
    strip = track.strips[0]
    if abs(strip.frame_end - strip.frame_start - frame_count) > 1e-4:
        raise ValueError("Animated GLB changed the duration of the baked loop")
    meshes = {obj.name: obj for obj in baker.skinned_meshes(arm)}
    mapping = {}
    for name, original in rest.items():
        if {mat.name for mat in meshes[name].data.materials} != materials[name]:
            raise ValueError(f"{name}: exported materials differ")
        imported = bind_positions(meshes[name])
        # glTF can split a source vertex at a seam. Count every imported
        # vertex and check that every original point is represented.
        distance, indices = cKDTree(original).query(imported)
        if max(distance.max(), cKDTree(imported).query(original)[0].max()) > .00001:
            raise ValueError(f"{name}: vertices differ in bind pose")
        mapping[name] = indices
    worst = dict(baked=0., between=0., near_ground=0.)
    peak = {}
    for quarter, expected in enumerate(reference):
        frame = strip.frame_start + quarter / 4
        bpy.context.scene.frame_set(int(frame), subframe=frame % 1)
        for name, points in expected.items():
            source = points[mapping[name]]
            actual = phase_f_parts.coordinates(meshes[name])
            delta = np.linalg.norm(actual - source, axis=1)
            category = "between" if quarter % 4 else "baked"
            idx = delta.argmax()
            if delta[idx] > worst[category]:
                worst[category] = float(delta[idx])
                peak[category] = dict(mesh=name, bone=owners[name][mapping[name][idx]], frame=frame)
            # Material points on or within 1% of a leg length above ground.
            # Keep their identities fixed even if neighboring faces touch.
            close = np.flatnonzero(source[:, 2] < .01 * leg_length)
            if len(close):
                idx = close[delta[close].argmax()]
                if "near_ground" not in peak or delta[idx] > worst["near_ground"]:
                    worst["near_ground"] = float(delta[idx])
                    peak["near_ground"] = dict(mesh=name, bone=owners[name][mapping[name][idx]], frame=frame)
    tolerance = min(.00005, .0001 * leg_length)
    report = dict(clip=clip, baked_frames=frame_count + 1, samples=len(reference),
                  tolerance_m=tolerance, tolerance_leg_lengths=tolerance / leg_length,
                  source_excursion_m=float(travel), maximum_error_m=worst,
                  maximum_error_leg_lengths={key: val / leg_length for key, val in worst.items()},
                  peak=peak)
    print(json.dumps(report), flush=True)
    if max(worst.values()) >= tolerance or "near_ground" not in peak:
        raise ValueError("Animated GLB exceeded the surface tolerance or yielded no ground-level samples")
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", choices=CASES, action="append", help="repeat to select fixtures")
    parser.add_argument("--out", type=Path, default=ROOT / "research/phase_f")
    parser.add_argument("--check-glb", action="store_true", help="round-trip each selected gait")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else [])
    for case in args.case or CASES:
        result, objects, pose = setup_case(case)
        sheet(case, result, objects, pose, args.out)
        if args.check_glb and case in GAITS:
            check_glb(result, objects, pose)


if __name__ == "__main__":
    main()
