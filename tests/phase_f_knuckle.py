"""Track the dorsal middle phalanges of a walking four-support rig in ground coordinates.

blender -b -t 2 --python-exit-code 1 -P tests/phase_f_knuckle.py
"""
import json
import math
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


def check_walk(recipe):
    result = builder.build(recipe, quality="preview")
    anim = Animator(result["rig"])
    fore = [s for s in anim.legs if s["l"]["uid"] == "fore"]
    assert len(anim.legs) == 4 and len(fore) == 2 and not anim.arms
    assert all(st["l"]["stance"] == "knuckle" for st in fore)
    vertices = [contact_vertices(result, st["l"]) for st in fore]
    coords = np.empty(3 * len(result["parts"].data.vertices), dtype=np.float32)
    separation = {name: float("inf") for name in vertices[0][1]}
    obj, arm = result["parts"], result["armature"]
    owners = {}
    for st in anim.legs:
        names = [anim.rig["names"][b] for b in st["bones"]]
        groups = {obj.vertex_groups[name].index for name in names}
        owners[st["l"]["name"]] = np.array([v.index for v in obj.data.vertices
                                            if any(w.group in groups and w.weight > 0 for w in v.groups)])
    fore_bones = [[arm.pose.bones[anim.rig["names"][b]] for b in st["bones"]] for st in fore]
    rest_wrist = [(elbow.bone.matrix_local.inverted_safe() @ wrist.bone.matrix_local).to_quaternion()
                  for _, elbow, wrist in fore_bones]
    hind_copies = {st["side"]: owners[st["l"]["name"]] for st in anim.legs if st["l"]["uid"] == "hind"}
    wrist_peak = [{"stance": 0., "swing": 0.} for _ in fore]
    previous_wrist = [None, None]
    step_change = 0.
    elbows = [[], []]
    upper_axes = [[], []]
    rear_gap = float("inf")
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
            shoulder, elbow, wrist = fore_bones[i]
            upper = (elbow.head - shoulder.head).normalized()
            lower = (wrist.head - elbow.head).normalized()
            elbows[i].append(math.degrees(upper.angle(lower)))
            upper_axes[i].append(upper)
            # Compare the actual moving hand relative to its forearm with the
            # same joint's fitted rest frame, including mounted/mirrored sockets.
            relative = (elbow.matrix.inverted_safe() @ wrist.matrix).to_quaternion()
            load = "swing" if st["swinging"] else "stance"
            deviation = math.degrees(rest_wrist[i].rotation_difference(relative).angle)
            wrist_peak[i][load] = max(wrist_peak[i][load], min(deviation, 360 - deviation))
            if previous_wrist[i] is not None:
                delta = math.degrees(previous_wrist[i].rotation_difference(relative).angle)
                step_change = max(step_change, min(delta, 360 - delta))
            previous_wrist[i] = relative
            # In this straight walk Blender -Y is forward. A positive gap
            # separates the entire moving forelimb, including the hand, from its hind leg.
            y = coords.reshape(-1, 3)[:, 1]
            gap = y[hind_copies[st["side"]]].min() - y[owners[st["l"]["name"]]].max()
            rear_gap = min(rear_gap, gap / length)
            assert heights[owners[st["l"]["name"]]].min() > -.001 * length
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
    elbow_range = [max(v) - min(v) for v in elbows]
    shoulder_range = [max(math.degrees(a.angle(b)) for a in axes for b in axes) for axes in upper_axes]
    assert all(max(values.values()) <= 18. for values in wrist_peak), wrist_peak
    assert step_change < 6., step_change
    assert min(elbow_range) > 25. and min(shoulder_range) > 12., (elbow_range, shoulder_range)
    assert rear_gap > .02, rear_gap
    return {"landings": landings, "lifts": lifts, "travel_leg_lengths": travel,
            "max_stance_drift_forelimb_lengths": max_drift, "max_ground_error_forelimb_lengths": max_height_error,
            "min_gap_above_highest_support_patch_forelimb_lengths": separation,
            "peak_swing_clearance_forelimb_lengths": clearance, "peak_wrist_departure_deg": wrist_peak,
            "max_wrist_change_per_sample_deg": step_change, "elbow_excursion_deg": elbow_range,
            "shoulder_excursion_deg": shoulder_range, "min_hindlimb_clearance_forelimb_lengths": float(rear_gap),
            "walk_speed_m_per_s": anim.speed, "cycle_seconds": anim.cycle_length(),
            "planted_travel_m": anim.speed * anim.cycle_length() * anim.duty}


def check(t=None):
    check_classification()
    report = check_walk(rigs.knuckle_walker())
    tilted = rigs.knuckle_walker()
    next(l for l in tilted["limbs"] if l["uid"] == "fore")["rot"] = [11, 5, -6]
    report["rotated_mount"] = check_walk(tilted)
    if t is not None:
        t.check(True, "Both forelimbs carry and recover the folded hands within their fitted wrist tolerance")
    return report


if __name__ == "__main__":
    print(json.dumps(check(), indent=2, default=lambda v: v.tolist()))  # numpy scalars and arrays
