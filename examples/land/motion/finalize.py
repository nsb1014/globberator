"""Finish the four Beagle performances on the fitted rig. Run inside Blender.

blender -b -t 2 --python-exit-code 1 -P finalize.py -- RUNTIME FITTED.blend OUTPUT
"""
import hashlib
import json
from math import pi, radians, sin
from pathlib import Path
import shutil
import sys

import bpy

runtime, source, out = (Path(value).resolve() for value in sys.argv[sys.argv.index("--") + 1:])
sys.path.insert(0, str(runtime))
from globberator import asset_audit, baker, export, file_format, library_motion
from globberator.animator import Animator, write_pose
from mathutils import Quaternion, Vector

FPS = baker.FPS
out.mkdir(parents=True, exist_ok=True)
bpy.ops.wm.open_mainfile(filepath=str(source), load_ui=False)
arm, = (obj for obj in bpy.context.scene.objects if obj.type == "ARMATURE")
rig = baker.fitted_rig_of(arm)
sys.path.insert(0, str(Path(__file__).resolve().parent))
import bounding_run
import relaxed_walk
durations = baker.bake_all(arm, ("idle",))
durations["walk"], walk_schedule = relaxed_walk.bake(arm, rig)
durations["run"], run_schedule = bounding_run.bake(arm, rig)

# Two control channels in native recipe axes. Positive pitch tips the muzzle
# downward. Nonuniform intervals distinguish the stronger first investigation.
keys = [
    (0, 0, 0), (8, 0, 0), (25, 30, 8), (36, 27, 9),
    (43, 38, 11), (50, 30, 10), (58, 36, 6), (66, 29, 4),
    (90, 0, 0), (98, 0, 0),
]


def sniff_angles(frame):
    for (f0, p0, y0), (f1, p1, y1) in zip(keys, keys[1:]):
        if frame <= f1:
            t = (frame - f0) / (f1 - f0)
            t *= t * (3 - 2 * t)
            return p0 + t * (p1 - p0), y0 + t * (y1 - y0)
    return 0., 0.


class Scenting(Animator):
    pitch = yaw = 0.

    def track(self, name):
        if name == "head_pitch":
            return self.pitch
        if name == "head_yaw":
            return self.yaw
        return super().track(name)


animator = Scenting(rig)
animator.play("idle")
animator.look_point = animator.rest[rig["spine"][-1]] + Vector((0, 0, 3))
poses = []
for frame in range(keys[-1][0] + 1):
    animator.pitch, animator.yaw = sniff_angles(frame)
    # A single closed breath keeps the paws at the same four contacts.
    animator.otime = 0.14 * sin(2 * pi * frame / keys[-1][0])
    animator.pose()
    write_pose(arm, animator)
    poses.append(baker._snapshot(arm))
action = baker._keyframe(arm, "sniff", poses)
for curve in baker._action_curves(action, getattr(arm.animation_data, "action_slot", None)):
    for key in curve.keyframe_points:
        key.interpolation = "LINEAR"
action[file_format.ACTION_LOOP] = False
action[file_format.ACTION_LENGTH] = keys[-1][0] / FPS
durations["sniff"] = action[file_format.ACTION_LENGTH]
baker._add_track(arm, "sniff", action)

# Author passive ear response on the two rigid pendant pivots. Moving the tip
# about the buried root keeps attachment measurable in the delivered mesh.
ears = [(arm.pose.bones.get("P_head_ear_L"), 1), (arm.pose.bones.get("P_head_ear_R"), -1)]
for track in arm.animation_data.nla_tracks:
    strip = track.strips[0]
    act = strip.action
    curves = baker._action_curves(act, getattr(strip, "action_slot", None))
    first, last = (round(f) for f in act.frame_range)
    for pb, side in ears:
        if pb is None:
            continue
        axis = pb.bone.matrix_local.to_3x3().inverted() @ Vector((1, 0, 0))
        path = pb.path_from_id("rotation_quaternion")
        channels = [curves.find(path, index=index) for index in range(4)]
        substeps = bounding_run.SUBSTEPS if track.name == "run" else 1
        for sample in range((last - first) * substeps + 1):
            frame = first + sample / substeps
            phase = (frame - first) / (last - first)
            if track.name == "sniff":
                pitch, _ = sniff_angles(frame - first)
                lag, _ = sniff_angles(max(0, frame - first - 3))
                swing = .28 * (lag - pitch) - .025 * pitch
            else:
                amplitude = {"idle": .65, "walk": 2.4, "run": 3.3}[track.name]
                cycles = 1 if track.name == "idle" else 2
                swing = amplitude * sin(2 * pi * phase * cycles - .7 + side * .08)
            orientation = Quaternion(axis, radians(swing))
            for index, curve in enumerate(channels):
                key = curve.keyframe_points.insert(frame, orientation[index], options={"REPLACE"})
                key.interpolation = "LINEAR"
        for curve in channels:
            curve.update()

# Save the review and fitted dimensions, replacing the input build's clip
# checks and file list with evidence from this curated export.
source_report = json.loads(source.with_suffix(".report.json").read_text())
report = {k: source_report[k] for k in (
    "name", "library_version", "neutral_review", "tip_fits", "bind", "triangles",
    "bones", "legs", "parts", "height", "length", "warnings",
) if k in source_report}
report.update(clips=durations, source_blend_sha256=hashlib.sha256(source.read_bytes()).hexdigest())
options = asset_audit.clip_options(rig, durations)
options["walk"]["stance"] = walk_schedule
options["run"]["stance"] = run_schedule
for name in durations:
    options[name]["loop"] = name != "sniff"
    if name in ("idle", "sniff"):
        options[name]["witnesses"] = [
            {"bone": rig["names"][leg["bones"][-1]], "max_drift": .005}
            for leg in rig["limbs"] if leg["role"] == "leg"
        ]
options["sniff"]["witnesses"].append({"bone": rig["names"][rig["spine"][-1]], "min_travel": .06})
meshes = baker.skinned_meshes(arm)
parts, = (m for m in meshes if "parts" in m.name.lower())
skin, = (m for m in meshes if m != parts)
for pb, side in ears:
    if pb is None:
        continue
    group = parts.vertex_groups[pb.name].index
    surface = [parts.matrix_world @ v.co for v in parts.data.vertices
               if any(g.group == group and g.weight > .99 for g in v.groups)]
    root = arm.matrix_world @ pb.bone.head_local
    tip = max(surface, key=lambda v: (v - root).length)
    for clip in durations:
        options[clip].setdefault("witnesses", []).append({
            "mesh": parts.name, "rest_position": list(tip), "carrier": pb.parent.name,
            "min_travel": .001,
        })
(out / "expectations.json").write_text(json.dumps(options, indent=2))
result = {"armature": arm, "parts": parts, "skin": skin}
arm.animation_data.action = None
idle = arm.animation_data.nla_tracks["idle"]
for track in arm.animation_data.nla_tracks:
    track.mute = track != idle
bpy.context.scene.frame_set(1)
bpy.context.scene.frame_end = round(durations["idle"] * FPS + 1)
sys.path.insert(0, str(Path(__file__).resolve().parent))
from viewport import configure
configure(arm, meshes, idle)
report["files"] = []
for fmt in ("blend", "glb"):
    target = out / f"beagle.{fmt}"
    if fmt == "glb":
        # The smoothed shoulder skin spans adjacent limb and spine bones. Keep
        # its additional JOINTS/WEIGHTS sets instead of truncating at four.
        export._select([arm, skin, parts])
        # Sample the subframe gallop IK at the solved rate while retaining the 30-fps
        # editable opening timeline and the same clip lengths in seconds.
        bpy.context.scene.render.fps = bounding_run.SUBSTEPS * FPS
        for track in arm.animation_data.nla_tracks:
            track.strips[0].scale = bounding_run.SUBSTEPS
        bpy.ops.export_scene.gltf(
            filepath=str(target), export_format="GLB", use_selection=True,
            export_yup=True, export_apply=False, export_skins=True,
            export_all_influences=True, export_animations=True,
            export_animation_mode="NLA_TRACKS", export_materials="EXPORT",
        )
        for track in arm.animation_data.nla_tracks:
            track.strips[0].scale = 1
        bpy.context.scene.render.fps = FPS
    else:
        export.export(result, str(target), fmt, animated=True)
    report["files"].append(target.name)
shutil.copyfile(source.with_suffix(".recipe.json"), out / "beagle.recipe.json")
checks = library_motion.check_baked(arm, durations, options)
for clip, schedule in (("walk", walk_schedule), ("run", run_schedule)):
    checks[clip]["contacts"] = {"status":"measured on reimport", "method":"authored planted-paw schedule",
                               "schedule":schedule}
report["contact"] = checks["walk"]["contacts"]["schedule"]
report["root_travel"] = {name:json.loads(arm.animation_data.nla_tracks[name].strips[0].action[file_format.ACTION_ROOT_TRAVEL]) for name in ("walk","run")}
report["checks"] = checks
report["export_checks"] = asset_audit.check_export(out / "beagle.glb", checks, options)
(out / "beagle.report.json").write_text(json.dumps(report, separators=(",",":")))
print("CURATED", durations, report["export_checks"]["status"])
