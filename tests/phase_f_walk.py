"""Measure the baked walking soles, pelvis and wrists on three upright rigs.

blender -b -t 2 --python-exit-code 1 -P tests/phase_f_walk.py -- /tmp/walk.json
"""
import json
from pathlib import Path
import sys

import bpy
import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from globberator import baker, file_format
from globberator.animator import Animator, C4i
from globberator.character import compile_recipe
from globberator.cli import build, reset
from tests import rigs
from tests.phase_e_fit import evaluated_positions
from tests.phase_f_bipeds import owner_indices

CASES = ("standard", "short-legged", "ball-hip")


def recipe(case):
    if case == "ball-hip":
        return rigs.ball_hip_humanoid(None)
    if case not in CASES:
        raise ValueError(case)
    short = case == "short-legged"
    return compile_recipe(dict(body_plan="humanoid", style="chibi" if short else "standard",
                               head_fraction=.57 if short else .2, face="round" if short else "oval",
                               eyes="small", hair="bald", feet="boots" if short else "bare"))


class Schedule:
    """Capture each baked key's ground travel, support state and active foot-roll pivot."""
    def __init__(self):
        self.frames = []

    def add(self, anim):
        legs = {}
        for leg in anim.legs:
            pitch, _ = anim._foot_roll(leg)
            contact = "heel" if pitch < -1e-6 else "toe" if pitch > 1e-6 else "sole"
            legs[leg["side"]] = (not leg["swinging"], leg["phase"] / anim.duty, contact)
        self.frames.append((np.array(anim.world.o), legs))


def measure(case):
    reset()
    result = build(recipe(case), "preview")
    arm, parts, rig = result["armature"], result["parts"], result["rig"]
    anim = Animator(rig)
    legs = {l["side"]: l for l in anim.legs}
    arms = {l["side"]: l for l in anim.arms}
    rest = evaluated_positions(parts)
    feet, probes = {}, {}
    for side, leg in legs.items():
        feet[side] = owner_indices(result, leg["l"], -1)
        local = rest[feet[side]] - np.asarray(leg["rest_j"][-1])
        probes[side] = {name: feet[side][np.linalg.norm(local - offset, axis=1).argmin()]
                        for name, offset in leg["contacts"].items()}

    # Bake from an older serialized armature. Its stored controls and socket
    # must recover the same sole as a fresh build, including mirrored boots.
    saved = json.loads(arm[file_format.ARMATURE_RIG])
    for limb in saved["limbs"]:
        limb.pop("walk_sole_z", None)
    arm[file_format.ARMATURE_RIG] = json.dumps(saved)
    for current, loaded in zip(rig["limbs"], baker.fitted_rig_of(arm)["limbs"]):
        if "walk_sole_z" in current:
            assert abs(current["walk_sole_z"] - loaded["walk_sole_z"]) < 1e-6, (case, loaded["name"])

    schedule = Schedule()
    baker.bake(arm, "walk", tracker=schedule)

    def head(limb, joint):
        bone = arm.pose.bones[rig["names"][limb["bones"][joint]]]
        return np.array(C4i @ (arm.matrix_world @ bone.head))

    frames = {s: [] for s in legs}
    joint_positions = []
    for i, (travel, state) in enumerate(schedule.frames[:-1]):  # omit duplicate loop end
        bpy.context.scene.frame_set(1 + i)
        joint_positions.append(np.array([bone.head[:] for bone in arm.pose.bones]))
        points = evaluated_positions(parts)
        pelvis = .5 * (head(legs[1], 0) + head(legs[-1], 0))
        for side, leg in legs.items():
            support, phase, patch = state[side]
            L = leg["length"]
            foot = points[feet[side]]
            bottom = foot[:, 1].min()
            band = foot[foot[:, 1] <= bottom + .002 * L]
            heel, toe = (points[probes[side][name]] for name in ("heel", "toe"))
            probe = probes[side][patch]
            # Register the heel, sole and toe to one footprint while tracking
            # the same loaded material throughout each part of stance.
            registered = (points[probe] + travel - rest[probe] + rest[probes[side]["sole"]]) / L
            frames[side].append(dict(
                frame=i, support=support, phase=phase, patch=patch, registered=registered,
                centroid=float((band[:, 2].mean() - pelvis[2]) / L),
                heel=float((heel[2] - pelvis[2]) / L), toe=float((toe[2] - pelvis[2]) / L),
                pitch_height=float((toe[1] - heel[1]) / L), floor=float(bottom / L),
                extension=float(np.linalg.norm(head(leg, -1) - head(leg, 0)) / L),
                ankle=float((head(leg, -1)[2] - pelvis[2]) / L),
                wrist=float((head(arms[side], -1)[2] - head(arms[side], 0)[2]) / arms[side]["length"])))

    sides = {}
    for side, samples in frames.items():
        loaded = sorted((s for s in samples if s["support"]), key=lambda s: s["phase"])
        start, mid, end = loaded[0], min(loaded, key=lambda s: abs(s["phase"] - .5)), loaded[-1]
        # Unwrap the stance that crosses the loop seam before comparing its
        # ground-coordinate material points with the initial heel strike.
        cycle_travel = (schedule.frames[-1][0] - schedule.frames[0][0]) / legs[side]["length"]
        drift = max(float(np.linalg.norm(s["registered"] - start["registered"] +
                                         (cycle_travel if s["frame"] < start["frame"] else 0.)))
                    for s in loaded)
        sides[str(int(side))] = dict(
            strike_mid_push_off=[{k: s[k] for k in ("phase", "patch", "centroid", "heel", "toe", "pitch_height")}
                                 for s in (start, mid, end)],
            support_keys=len(loaded), support_keys_ahead=sum(s["centroid"] > 0 for s in loaded),
            max_registered_drift=drift, max_support_height=max(abs(s["floor"]) for s in loaded),
            swing_clearance=max(s["floor"] for s in samples if not s["support"]),
            max_swing_extension=max(s["extension"] for s in samples if not s["support"]),
            wrist_range=[min(s["wrist"] for s in samples), max(s["wrist"] for s in samples)],
            wrist_ankle_correlation=float(np.corrcoef([s["wrist"] for s in samples], [s["ankle"] for s in samples])[0, 1]))
    # Apply the suite's no-pop check to the evaluated action, including its seam.
    poses = np.asarray(joint_positions)
    steps = np.linalg.norm(np.roll(poses, -1, axis=0) - poses, axis=2).max(axis=1)
    neighbors = .5 * (np.roll(steps, 1) + np.roll(steps, -1))
    moving = steps > .01 * max(rig["leg_len"], rig["body_len"], 2 * rig["body_h"])
    worst = float((steps[moving] / np.maximum(1e-6, neighbors[moving])).max())
    return dict(case=case, frames=len(schedule.frames) - 1, max_baked_step_ratio=worst, sides=sides)


def validate(row):
    assert row["max_baked_step_ratio"] <= 3., (row["case"], row["max_baked_step_ratio"])
    for side, metrics in row["sides"].items():
        start, mid, end = metrics["strike_mid_push_off"]
        label = (row["case"], side, metrics)
        assert start["centroid"] > .04 and abs(mid["centroid"]) < .065 and end["centroid"] < -.08, label
        assert mid["heel"] <= .02 and mid["toe"] >= -.02, label
        assert metrics["support_keys_ahead"] / metrics["support_keys"] <= .7, label
        assert end["pitch_height"] < mid["pitch_height"] - .01, label
        if start["patch"] == "heel":
            assert start["pitch_height"] > mid["pitch_height"] + .01, label
        if row["case"] == "ball-hip":
            assert metrics["max_swing_extension"] < .995, (label, "unloaded knee reached lockout")
        assert metrics["max_support_height"] < .015 and metrics["max_registered_drift"] < .025, label
        assert metrics["swing_clearance"] > .06 and metrics["wrist_ankle_correlation"] < -.8, label
        assert metrics["wrist_range"][0] < -.1 and metrics["wrist_range"][1] > .1, label


def check(t):
    for case in CASES:
        validate(measure(case))
        t.check(True, f"{case} walk passes over its fitted sole with reciprocal wrists")


if __name__ == "__main__":
    report = [measure(case) for case in CASES]
    print(json.dumps(report), flush=True)
    if "--" in sys.argv:
        Path(sys.argv[sys.argv.index("--") + 1]).write_text(json.dumps(report, indent=2) + "\n")
    for row in report:
        validate(row)
