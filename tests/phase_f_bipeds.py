"""Measure three matched skinned bipeds over one steady run.

blender -b -t 2 --python-exit-code 1 -P tests/phase_f_bipeds.py -- /tmp/bipeds.json
"""
from itertools import groupby
import json
import math
from pathlib import Path
import sys

import bpy
import numpy as np
from mathutils import Vector

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from globberator.animator import Animator, write_pose
from globberator.cli import build, reset
from globberator.leg_pose import joints
from tests import rigs
from tests.phase_e_fit import evaluated_positions, tree, triangles

VARIANTS = ("armless", "conventional", "remounted")
SAMPLES = 48
# Distances as fractions of the fitted hip-to-ankle chain length.
MAX_DRIFT = .025
MAX_STANCE_HEIGHT = .025
MIN_FLIGHT_HEIGHT = .003


def recipe(variant):
    """A single neutral host, mirrored plantigrade legs, identical run settings."""
    if variant not in VARIANTS:
        raise ValueError(variant)
    length = rigs.chain_length("leg_plantigrade")
    spine = rigs._tube(6, .9 * length, .24 * length, upright=True, base=1.05 * length)
    host = rigs._recipe("run_" + variant, spine, gait="humanoid")
    limbs = [dict(op="add_limb", uid="leg", family="leg_plantigrade", u=.2, theta=0)]
    if variant != "armless":
        fit = dict(u=.72, theta=0)
        if variant == "remounted":
            fit = dict(u=.62, theta=20, rot=[15, 10, 0], bend_limits=[[22, 36]])
        limbs.append(dict(op="add_limb", uid="arm", family="arm_grasping", **fit))
    return rigs._build(host, limbs)


def owner_indices(result, limb, first=0):
    names = result["rig"]["names"]
    bone = result["armature"].data.bones[names[limb["bones"][first]]]
    owners = {child.name for child in (bone, *bone.children_recursive)}
    mesh = result["parts"]
    groups = {g.index for g in mesh.vertex_groups if g.name in owners}
    return np.array([v.index for v in mesh.data.vertices if v.groups and
                     max(v.groups, key=lambda g: g.weight).group in groups])


def surface(indices, faces):
    subset = faces[np.isin(faces, indices).all(axis=1)]
    assert len(subset), "Empty mesh region"
    return subset


def signed_bend(anim, limb):
    root, elbow, wrist = joints(anim, limb)
    before, after = elbow - root, wrist - elbow
    axis = anim.G[limb["bones"][0]].b @ limb["bend_ref"][0]
    return math.copysign(math.degrees(before.angle(after)), before.cross(after).dot(axis))


def span(values):
    return float(np.ptp(values))


def skinned_stride(result, anim):
    """Yield evaluated mesh positions and the posed torso for each steady-run sample."""
    anim.play("run")
    dt = anim.cycle_length() / SAMPLES
    for _ in range(3 * SAMPLES):
        anim.step(dt)
    body = result["skin"]
    body_faces = triangles(body.data)
    for _ in range(SAMPLES):
        write_pose(result["armature"], anim)
        bpy.context.view_layer.update()
        trunk = tree(evaluated_positions(body), body_faces) if anim.arms else None
        yield evaluated_positions(result["parts"]), trunk
        anim.step(dt)


def count_arm_intersections(counts, points, arm_faces, leg_faces, trunk):
    arm_surface = tree(points, arm_faces)
    counts["arm_body"] += bool(arm_surface.overlap(trunk))
    counts["arm_leg"] += bool(arm_surface.overlap(tree(points, leg_faces)))


def measure(variant):
    reset()
    result = build(recipe(variant), "preview")
    rig, parts, body = result["rig"], result["parts"], result["skin"]
    anim = Animator(rig)
    legs = {leg["side"]: leg for leg in anim.legs}
    arms = {arm["side"]: arm for arm in anim.arms}
    assert len(legs) == 2 and len(arms) == (0 if variant == "armless" else 2)
    rest = evaluated_positions(parts)
    faces, body_faces = triangles(parts.data), triangles(body.data)
    feet, probes, leg_faces, arm_faces = {}, {}, {}, {}
    for side, leg in legs.items():
        foot = owner_indices(result, leg["l"], -1)
        feet[side] = foot
        # Fixed mesh vertices nearest the authored contact landmarks, measured
        # in their own heel/flat/toe interval as the loaded material changes.
        relative = rest[foot] - np.array(leg["rest_j"][-1])
        probes[side] = {name: foot[np.argmin(np.linalg.norm(relative - np.asarray(offset), axis=1))]
                        for name, offset in leg["contacts"].items()}
        leg_faces[side] = surface(owner_indices(result, leg["l"]), faces)
    seat_extent = {}
    neutral_trunk = tree(evaluated_positions(body), body_faces)
    for side, arm in arms.items():
        # Measure how far the modeled shoulder already seats inside the host.
        # Allow 5% of upper-arm length for movement at the shoulder seam.
        vertices = owner_indices(result, arm["l"])
        shoulder, elbow, _ = arm["rest_j"]
        shaft = np.asarray(elbow - shoulder)
        fraction = (rest - np.asarray(shoulder)) @ shaft / (shaft @ shaft)
        whole = surface(vertices, faces)
        seated = [i for i, _ in tree(rest, whole).overlap(neutral_trunk)]
        extent = max(fraction[whole[seated]].flat, default=0.)
        assert extent < .65, (variant, "shoulder seat extends down shaft", extent)
        seat_extent[str(side)] = float(extent)
        arm_faces[side] = surface(vertices[fraction[vertices] > extent + .05], faces)
    length = anim.leg_len
    drift = height_error = flight = 0.
    collisions = {"arm_body": 0, "arm_leg": 0}
    min_foot_gap = math.inf
    registered_drift = 0.
    anchor = {}
    knees = {side: [] for side in legs}
    sagittal = {side: [] for side in legs}
    support_patch = {side: [] for side in legs}
    spine = rig["spine"]
    carrier = spine[rig["hub"]]
    # The center of the rigid torso's longitudinal axis, carried by its skin owner.
    body_midpoint = (anim.rest[spine[0]] + anim.rest[spine[-1]]) * .5 - anim.rest[carrier]
    signs, trace, pelvis, torso, airborne = [], [], [], [], []
    wrist = {side: [] for side in arms}
    elbow = {side: [] for side in arms}
    ankle = {side: [] for side in legs}
    angles = {side: [] for side in arms}
    base = {}
    stances = {side: 0 for side in legs}
    for points, trunk in skinned_stride(result, anim):
        torso_z = (anim.G[carrier] @ body_midpoint).z
        support, low = [], []
        for side, leg in legs.items():
            lowest = points[feet[side], 1].min()
            low.append(lowest / length)
            knees[side].append(signed_bend(anim, leg))
            hip, knee, end = joints(anim, leg)
            sagittal[side].append([(v.z - torso_z) / length for v in (hip, knee, end)])
            ankle[side].append(end.z - hip.z)
            if leg["swinging"]:
                anchor.pop(side, None)
                base.pop(side, None)
            else:
                support.append(side)
                stances[side] += 1
                height_error = max(height_error, abs(lowest) / length)
                phase = leg["stance_t"]
                contact = "heel" if phase < .15 else "toe" if phase > .6 else "sole"
                index = probes[side][contact]
                world = anim.world @ Vector(points[index])
                # Measure the loaded material itself against the vertical through
                # the torso. Registering all three patches to the sole would
                # hide the change in load from heel strike to toe-off here.
                support_patch[side].append((leg["phase"] / anim.duty, (points[index, 2] - torso_z) / length))
                # Register heel and toe to the sole's neutral footprint. A jump
                # when the loaded patch changes counts as drift as well.
                neutral_offset = rest[index] - rest[probes[side]["sole"]]
                registered = world - anim.world.b @ Vector(neutral_offset)
                first_contact = anchor.setdefault(side, registered)
                registered_drift = max(registered_drift, (registered - first_contact).length / length)
                if side not in base or base[side][0] != contact:
                    base[side] = (contact, world.copy())
                drift = max(drift, (world - base[side][1]).length / length)
        gap = points[feet[1], 0].min() - points[feet[-1], 0].max()
        min_foot_gap = min(min_foot_gap, gap / length)
        signs.append(tuple(support))
        airborne.append(not support and min(low) > MIN_FLIGHT_HEIGHT)
        if not support:
            flight = max(flight, min(low))
        hub = anim.G[rig["spine"][rig["hub"]]]
        forward = hub.b.col[2]
        for side, arm in arms.items():
            root, hinge, end = joints(anim, arm)
            elbow[side].append((hinge - root).dot(forward) / arm["lengths"][0])
            wrist[side].append((end - root).dot(forward))
            angles[side].append(signed_bend(anim, arm))
            count_arm_intersections(collisions, points, arm_faces[side], leg_faces[side], trunk)
        pelvis.append(hub.o.y / length)
        # The solid torso has one skin owner. Its lateral lean comes from
        # that bone rather than the freely posing bones inside the rigid tube.
        torso.append(math.degrees(math.atan2(hub.b.col[1].x, hub.b.col[1].y)))
        trace.append([anim.world.o.z, *hub.o, torso[-1], *(ankle[s][-1] for s in sorted(legs))])
    sagittal_summary = {}
    for side, samples in sagittal.items():
        hip, knee, ankle_z = np.transpose(samples)
        stance = sorted(support_patch[side])
        mid = min(stance, key=lambda item: abs(item[0] - .5))
        sagittal_summary[str(side)] = dict(
            hip=[float(hip.min()), float(hip.max())], knee=[float(knee.min()), float(knee.max())],
            ankle=[float(ankle_z.min()), float(ankle_z.max())],
            contact_at_strike=float(stance[0][1]), contact_at_midstance=float(mid[1]),
            contact_at_toe_off=float(stance[-1][1]))
    flight_interval = max((sum(1 for _ in frames) for airborne_now, frames in
                          groupby(airborne + airborne) if airborne_now), default=0)
    report = dict(variant=variant, samples=SAMPLES, cycle_seconds=anim.cycle_length(),
                  leg_length=length, planted_samples={str(k): v for k, v in stances.items()},
                  consecutive_clear_flight_samples=flight_interval,
                  double_support_samples=sum(len(s) > 1 for s in signs),
                  max_planted_drift=float(drift), max_stance_height=float(height_error),
                  flight_samples=sum(not s for s in signs), max_flight_clearance=float(flight),
                  pelvis_vertical_span=span(pelvis), torso_roll_span_deg=span(torso),
                  shoulder_seat_fraction=seat_extent, collision_samples=collisions, min_foot_gap=float(min_foot_gap),
                  registered_footprint_drift=float(registered_drift),
                  torso_relative_fore_aft=sagittal_summary,
                  knees={str(s): dict(bend_deg=[min(a), max(a)], limits=legs[s]["l"]["joint_limits"][0])
                         for s, a in knees.items()},
                  flight_pelvis_gain=float(np.mean([p for p, s in zip(pelvis, signs) if not s])
                                           - np.mean([p for p, s in zip(pelvis, signs) if s])),
                  arms={})
    for side, arm in arms.items():
        report["arms"][str(side)] = dict(
            wrist_ankle_correlation=float(np.corrcoef(wrist[side], ankle[side])[0, 1]),
            wrist_travel=span(wrist[side]) / arm["length"],
            wrist_fore_aft=[min(wrist[side]) / arm["length"], max(wrist[side]) / arm["length"]],
            elbow_fore_aft=[min(elbow[side]), max(elbow[side])],
            elbow_bend_deg=[min(angles[side]), max(angles[side])],
            limits=arm["l"]["joint_limits"][0])
    return report, np.array(trace)


def validate(row):
    label = row["variant"]
    assert min(row["planted_samples"].values()) >= 6, (label, "stance", row)
    assert max(row["max_planted_drift"], row["registered_footprint_drift"]) <= MAX_DRIFT, (label, "drift", row)
    assert row["max_stance_height"] <= MAX_STANCE_HEIGHT, (label, "height", row)
    assert row["consecutive_clear_flight_samples"] >= 2 and row["double_support_samples"] == 0, (label, "flight", row)
    assert row["flight_pelvis_gain"] > .01 and row["torso_roll_span_deg"] > 1, (label, "body", row)
    for stride in row["torso_relative_fore_aft"].values():
        # The mounted hips stay beneath the trunk. Each thigh extends behind
        # its vertical centerline before the knee leads the next recovery.
        assert max(abs(z) for z in stride["hip"]) < .08, (label, "hips", stride)
        assert stride["knee"][0] < -.07 and stride["knee"][1] > .15, (label, "thigh sweep", stride)
        assert stride["ankle"][0] < -.30 and stride["ankle"][1] > .10, (label, "ankle sweep", stride)
        assert abs(stride["contact_at_midstance"]) < .065, (label, "loaded sole ahead of torso", stride)
        assert stride["contact_at_strike"] > .06 and stride["contact_at_toe_off"] < -.06, (label, "support", stride)
    for knee in row["knees"].values():
        lo, hi = knee["limits"]
        minimum, maximum = knee["bend_deg"]
        assert lo - .5 <= minimum < maximum <= hi + .5, (label, "knee", knee)
    assert not any(row["collision_samples"].values()) and row["min_foot_gap"] > 0, (label, "clearance", row)
    for arm in row["arms"].values():
        assert arm["wrist_travel"] > .08 and arm["wrist_ankle_correlation"] < -.5, (label, "timing", arm)
        # Project onto the rendered torso's forward axis. A wrist oscillating
        # entirely behind the shoulder can still correlate strongly with the ankle.
        back, front = arm["wrist_fore_aft"]
        assert back < -.15 and front > .3, (label, "wrist passes shoulder", arm)
        back, front = arm["elbow_fore_aft"]
        assert back < -.25 and front > .2, (label, "upper arm passes shoulder", arm)
        lo, hi = arm["limits"]
        minimum, maximum = arm["elbow_bend_deg"]
        assert lo - .5 <= minimum <= maximum <= hi + .5, (label, "elbow", arm)
        assert minimum >= min(45, lo + .2 * (hi - lo)) - .5 and maximum >= min(65, hi - 2), (label, "run flexion", arm)
        assert maximum - minimum >= min(12, .35 * (hi - lo)), (label, "active elbow", arm)


def run_all():
    baseline, reports = None, []
    for variant in VARIANTS:
        row, trace = measure(variant)
        if baseline is None:
            baseline = trace
        row["max_shared_gait_difference"] = float(np.abs(trace - baseline).max())
        print(json.dumps(row), flush=True)
        reports.append(row)
    for row in reports:
        validate(row)
        assert row["max_shared_gait_difference"] < 1e-4, row
    return reports


def compiled_arm_clearance():
    """Exercise the character compiler's custom elbow plane and its fitted hand geometry."""
    from globberator.character import compile_recipe

    reset()
    brief = dict(body_plan="humanoid", style="standard", head_fraction=.2, face="oval",
                 eyes="small", hair="bald", feet="bare")
    result = build(compile_recipe(brief), "preview")
    anim = Animator(result["rig"])
    faces = triangles(result["parts"].data)
    legs = {leg["side"]: surface(owner_indices(result, leg["l"]), faces) for leg in anim.legs}
    forearms = {arm["side"]: surface(owner_indices(result, arm["l"], 1), faces) for arm in anim.arms}
    assert len(forearms) == 2
    counts = {"arm_body": 0, "arm_leg": 0}
    for points, trunk in skinned_stride(result, anim):
        for side, forearm in forearms.items():
            count_arm_intersections(counts, points, forearm, legs[side], trunk)
    return counts


def check(t):
    for row in run_all():
        t.check(True, f"Phase F {row['variant']} matched run")
    counts = compiled_arm_clearance()
    t.check(not any(counts.values()), f"Compiled character forearms and hands clear torso and thighs {counts}")


if __name__ == "__main__":
    reports = run_all()
    if "--" in sys.argv:
        path = Path(sys.argv[sys.argv.index("--") + 1])
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(reports, indent=2) + "\n")
