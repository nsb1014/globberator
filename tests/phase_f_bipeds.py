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
    anim.play("run")
    dt = anim.cycle_length() / SAMPLES
    for _ in range(3 * SAMPLES):
        anim.step(dt)
    length = anim.leg_len
    drift = height_error = flight = 0.
    collisions = {"arm_body": 0, "arm_leg": 0}
    min_foot_gap = math.inf
    registered_drift = 0.
    anchor = {}
    knees = {side: [] for side in legs}
    signs, trace, pelvis, torso, airborne = [], [], [], [], []
    wrist = {side: [] for side in arms}
    ankle = {side: [] for side in legs}
    angles = {side: [] for side in arms}
    base = {}
    stances = {side: 0 for side in legs}
    for _ in range(SAMPLES):
        write_pose(result["armature"], anim)
        bpy.context.view_layer.update()
        points = evaluated_positions(parts)
        if arms:
            trunk = tree(evaluated_positions(body), body_faces)
        support, low = [], []
        for side, leg in legs.items():
            lowest = points[feet[side], 1].min()
            low.append(lowest / length)
            knees[side].append(signed_bend(anim, leg))
            hip, _, end = joints(anim, leg)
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
        for side, arm in arms.items():
            root, _, end = joints(anim, arm)
            wrist[side].append(end.z - root.z)
            angles[side].append(signed_bend(anim, arm))
            arm_surface = tree(points, arm_faces[side])
            collisions["arm_body"] += bool(arm_surface.overlap(trunk))
            collisions["arm_leg"] += bool(arm_surface.overlap(tree(points, leg_faces[side])))
        hub = anim.G[rig["spine"][rig["hub"]]]
        pelvis.append(hub.o.y / length)
        # The solid torso has one skin owner. Its lateral lean comes from
        # that bone rather than the freely posing bones inside the rigid tube.
        torso.append(math.degrees(math.atan2(hub.b.col[1].x, hub.b.col[1].y)))
        trace.append([anim.world.o.z, *hub.o, torso[-1], *(ankle[s][-1] for s in sorted(legs))])
        anim.step(dt)
    flight_interval = max((sum(1 for _ in frames) for airborne_now, frames in
                          groupby(airborne + airborne) if airborne_now), default=0)
    report = dict(variant=variant, samples=SAMPLES, cycle_seconds=dt * SAMPLES,
                  leg_length=length, planted_samples={str(k): v for k, v in stances.items()},
                  consecutive_clear_flight_samples=flight_interval,
                  double_support_samples=sum(len(s) > 1 for s in signs),
                  max_planted_drift=float(drift), max_stance_height=float(height_error),
                  flight_samples=sum(not s for s in signs), max_flight_clearance=float(flight),
                  pelvis_vertical_span=span(pelvis), torso_roll_span_deg=span(torso),
                  shoulder_seat_fraction=seat_extent, collision_samples=collisions, min_foot_gap=float(min_foot_gap),
                  registered_footprint_drift=float(registered_drift),
                  knees={str(s): dict(bend_deg=[min(a), max(a)], limits=legs[s]["l"]["joint_limits"][0])
                         for s, a in knees.items()},
                  flight_pelvis_gain=float(np.mean([p for p, s in zip(pelvis, signs) if not s])
                                           - np.mean([p for p, s in zip(pelvis, signs) if s])),
                  arms={})
    for side, arm in arms.items():
        report["arms"][str(side)] = dict(
            wrist_ankle_correlation=float(np.corrcoef(wrist[side], ankle[side])[0, 1]),
            wrist_travel=span(wrist[side]) / arm["length"],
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
    for knee in row["knees"].values():
        lo, hi = knee["limits"]
        minimum, maximum = knee["bend_deg"]
        assert lo - .5 <= minimum < maximum <= hi + .5, (label, "knee", knee)
    assert not any(row["collision_samples"].values()) and row["min_foot_gap"] > 0, (label, "clearance", row)
    for arm in row["arms"].values():
        assert arm["wrist_travel"] > .08 and arm["wrist_ankle_correlation"] < -.5, (label, "timing", arm)
        lo, hi = arm["limits"]
        minimum, maximum = arm["elbow_bend_deg"]
        assert lo - .5 <= minimum <= maximum <= hi + .5, (label, "elbow", arm)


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


def check(t):
    for row in run_all():
        t.check(True, f"Phase F {row['variant']} matched run")


if __name__ == "__main__":
    reports = run_all()
    if "--" in sys.argv:
        path = Path(sys.argv[sys.argv.index("--") + 1])
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(reports, indent=2) + "\n")
