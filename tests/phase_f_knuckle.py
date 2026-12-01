"""Track the dorsal middle phalanges of a walking four-support rig in ground coordinates.

blender -b -t 2 --python-exit-code 1 -P tests/phase_f_knuckle.py
"""
import json
from pathlib import Path
import sys

import bpy
import numpy as np
from mathutils import Matrix, Vector

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from globberator import builder
from globberator.animator import Animator, write_pose
from globberator.spine import Spine
from tests import rigs


def contact_vertices(result, hand):
    """Find the lowest vertex of each support patch and partition the remaining wrist-owned skin.

    Use the transverse finger strips of the static hand check, measured in the authored tip frame.
    """
    obj = result["parts"]
    wrist = Vector(hand["joints"][-1])
    basis = Matrix(hand["tip_frame"]).inverted()
    owner = obj.vertex_groups[result["rig"]["names"][hand["bones"][-1]]].index
    digits = [[], [], []]
    regions = {name: [] for name in ("thumb", "little finger", "tucked fingertips", "palm and proximal skin")}
    # Include the rounded ends of the middle phalanges in their support patches.
    # In the folded tip frame negative Y points from the palm toward the folded tips.
    strips = ((-.041, -.021), (-.020, 0), (0, .019))
    for v in obj.data.vertices:
        if not any(g.group == owner and g.weight > .95 for g in v.groups):
            continue
        p = basis @ (builder.C3.transposed() @ v.co - wrist) / hand["tip_scale"]
        finger = next((i for i, (lo, hi) in enumerate(strips) if lo < p.x < hi), None)
        if finger is not None and -.048 <= p.y <= .005:
            digits[finger].append((p.z, v.index))
        elif p.x < -.044:
            regions["thumb"].append(v.index)
        elif p.x >= .019:
            regions["little finger"].append(v.index)
        elif p.y < -.048:
            regions["tucked fingertips"].append(v.index)
        else:
            regions["palm and proximal skin"].append(v.index)
    assert all(digits), f"missing middle phalanx on {hand['name']}"
    assert all(regions.values()), f"missing hand surface on {hand['name']}"
    return [max(points)[1] for points in digits], {k: np.array(v) for k, v in regions.items()}


def check_classification():
    for changes, expected in [({"scale": .55}, "arm"), ({"tip_params": {"knuckle_walk": .5}}, "arm"),
                              ({"motion": "tail"}, "tail")]:
        recipe = rigs.knuckle_walker()
        hand = next(l for l in recipe["limbs"] if l["uid"] == "fore")
        hand.update(changes)
        assembly = builder.Builder(recipe)
        spine = Spine(assembly.recipe["spine"])
        assembly.resolve_limbs(spine)
        assembly.ground_level(spine)
        assert [l["role"] for l in assembly.limbs if l["uid"] == "fore"] == [expected, expected]


def check(t=None):
    check_classification()
    result = builder.build(rigs.knuckle_walker(), quality="preview")
    anim = Animator(result["rig"])
    fore = [s for s in anim.legs if s["l"]["uid"] == "fore"]
    assert len(anim.legs) == 4 and len(fore) == 2 and not anim.arms
    assert all(st["l"]["stance"] == "knuckle" for st in fore)
    vertices = [contact_vertices(result, st["l"]) for st in fore]
    coords = np.empty(3 * len(result["parts"].data.vertices), dtype=np.float32)
    separation = {name: float("inf") for name in vertices[0][1]}
    anim.play("walk")
    interval = anim.cycle_length() / 64
    planted = [None, None]
    landings, lifts = [0, 0], [0, 0]
    max_drift = max_height_error = 0.
    clearance = [0., 0.]
    fore_only = set()
    start = anim.world.o.copy()
    for frame in range(129):
        if frame:
            anim.step(interval)
        write_pose(result["armature"], anim, root_motion=True)
        bpy.context.view_layer.update()
        obj = result["parts"].evaluated_get(bpy.context.evaluated_depsgraph_get())
        obj.data.vertices.foreach_get("co", coords)
        world_z = np.asarray(obj.matrix_world)[2]
        heights = np.einsum("ij,j->i", coords.reshape(-1, 3), world_z[:3]) + world_z[3]
        standing = [st["side"] for st in fore if not st["swinging"]]
        if len(standing) == 1:
            fore_only.add(standing[0])
        for i, st in enumerate(fore):
            patches, regions = vertices[i]
            points = [obj.matrix_world @ obj.data.vertices[index].co for index in patches]
            length = st["length"]
            # Allow one sample at the phase wrap for floating point timing.
            if min(st["phase"], 1 - st["phase"], abs(st["phase"] - anim.duty)) > 1 / 64:
                assert st["swinging"] == (st["phase"] > anim.duty)
            if st["swinging"]:
                lifts[i] += planted[i] is not None
                planted[i] = None
                clearance[i] = max(clearance[i], min(p.z for p in points) / length)
            else:
                # Every vertex outside the three patches must clear even the highest
                # of the three patch minima. Check both hands on every planted frame.
                highest_patch = max(p.z for p in points)
                for region, indices in regions.items():
                    gap = (heights[indices].min() - highest_patch) / length
                    separation[region] = min(separation[region], gap)
                if planted[i] is None:
                    landings[i] += frame > 0
                    planted[i] = points
                max_drift = max(max_drift, max((a - b).length for a, b in zip(points, planted[i])) / length)
                max_height_error = max(max_height_error, max(abs(p.z) for p in points) / length)
    travel = (anim.world.o - start).length / anim.leg_len
    assert fore_only == {-1., 1.} and min(landings) >= 2 and min(lifts) >= 2
    assert travel > .5 and min(clearance) > .03, (travel, clearance)
    assert max_drift < .02 and max_height_error < .01, (max_drift, max_height_error)
    assert min(separation.values()) > 0, separation
    if t is not None:
        t.check(True, "Both knuckle rows plant and lift in phase as the trunk advances")
    return {"landings": landings, "lifts": lifts, "travel_leg_lengths": travel,
            "max_stance_drift_forelimb_lengths": max_drift, "max_ground_error_forelimb_lengths": max_height_error,
            "min_gap_above_highest_support_patch_forelimb_lengths": separation,
            "peak_swing_clearance_forelimb_lengths": clearance}


if __name__ == "__main__":
    print(json.dumps(check(), indent=2))
