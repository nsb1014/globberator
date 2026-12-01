"""Check digitigrade pad contact on baked and native walks.

blender -b -t 2 --python-exit-code 1 -P tests/phase_f_paw_contact.py
"""
import json
import math
from pathlib import Path
import sys

import bpy
import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from globberator import baker, builder, file_format
from globberator.animator import Animator, write_pose
from tests import rigs
from tests.phase_f_bipeds import owner_indices

GROUND_BAND = .0025  # fraction of fitted leg length
MAX_DRIFT = .025


def measure(result, samples):
    """Follow each loaded material point from its first ground-band sample."""
    obj = result["parts"]
    points = np.empty((len(obj.data.vertices), 3), dtype=np.float32)
    feet = {l["name"]: owner_indices(result, l, -1) for l in result["rig"]["limbs"]}
    anchored = {k: np.full((len(idx), 2), np.nan) for k, idx in feet.items()}
    stats = {k: dict(height=0., drift=0., stance_samples=0, push_samples=0) for k in feet}
    scale = result["rig"]["leg_len"]
    for travel, phases, duty in samples:
        mesh = obj.evaluated_get(bpy.context.evaluated_depsgraph_get()).data
        mesh.vertices.foreach_get("co", points.ravel())
        for name, idx in feet.items():
            anchor = anchored[name]
            phase = phases[name]
            if 1. - phase < 1e-7:
                phase = 0.
            if phase > duty + 1e-7:
                anchor[:] = np.nan
                continue
            paw = points[idx] / scale
            height = paw[:, 2]
            near = np.abs(height) <= GROUND_BAND
            xy = paw[:, :2].copy()
            xy[:, 1] -= travel / scale   # baked -Y forward, restored root travel
            anchor[~near] = np.nan
            new = near & np.isnan(anchor[:, 0])
            anchor[new] = xy[new]
            metrics = stats[name]
            if near.any():
                drift = np.linalg.norm(xy[near] - anchor[near], axis=1).max()
                metrics["drift"] = max(metrics["drift"], float(drift))
            metrics["height"] = max(metrics["height"], abs(float(height.min())))
            metrics["stance_samples"] += 1
            metrics["push_samples"] += int(phase > .85 * duty)
    for name, metrics in stats.items():
        assert metrics["stance_samples"] and metrics["push_samples"], name
        assert metrics["drift"] < MAX_DRIFT, (name, metrics)
        assert metrics["height"] <= GROUND_BAND, (name, metrics)
    return stats


def native(result, steps):
    anim = Animator(result["rig"])
    anim.play("walk")
    dt = anim.cycle_length() / steps
    for _ in range(round(steps) * 3):
        anim.step(dt)
    for _ in range(2 * round(steps) + 1):
        write_pose(result["armature"], anim)
        bpy.context.view_layer.update()
        yield anim.world.o.z, {s["l"]["name"]: s["phase"] for s in anim.legs}, anim.duty
        anim.step(dt)


def baked(result):
    anim = Animator(result["rig"])
    anim.play("walk")
    travel = {}
    arm = result["armature"]
    baker.bake_all(arm, ["walk"], travel=travel)
    track = arm.animation_data.nla_tracks["walk"]
    track.mute = False
    strip = track.strips[0]
    roots = np.array(travel["walk"]["samples"])
    frames = len(roots) - 1
    try:
        for quarter in range(8 * frames + 1):
            time = quarter / 4
            frame = time % frames
            at = strip.frame_start + frame
            bpy.context.scene.frame_set(math.floor(at), subframe=at % 1)
            offset = np.interp(frame, np.arange(frames + 1), roots[:, 2]) + (time // frames) * roots[-1, 2]
            yield offset, {s["l"]["name"]: (frame / frames + s["offset"]) % 1 for s in anim.legs}, anim.duty
    finally:
        track.mute = True


def check(t=None):
    r = builder.build(rigs.pawed_quadruped(), quality="preview")
    # Integral and slightly short endpoint times exercise rounding. An odd
    # sample count places both touchdown and toe-off in the middle of a step.
    report = {str(steps): measure(r, native(r, steps)) for steps in (26, 26 + 1e-8, 31)}
    # Rebake the stored rig format immediately preceding fitted roll samples.
    # The original wrist/ankle sockets and the neutral sole offset must survive.
    arm = r["armature"]
    old = json.loads(arm[file_format.ARMATURE_RIG])
    for limb in old["limbs"]:
        del limb["pad_roll_surface"]
    arm[file_format.ARMATURE_RIG] = json.dumps(old)
    recovered = baker.fitted_rig_of(arm)
    for current, restored in zip(r["rig"]["limbs"], recovered["limbs"]):
        assert np.allclose(current["pad_roll_surface"], restored["pad_roll_surface"])
        assert current["sole_local"] == restored["sole_local"]
    report["baked"] = measure(r, baked(r))
    if t is not None:
        t.check(True, "Both digitigrade paw pairs hold their material contacts from strike through push-off")
    return report


if __name__ == "__main__":
    print(json.dumps(check(), indent=2))
