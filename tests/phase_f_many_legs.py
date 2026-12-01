"""Inspect the baked walking skins of the six- and eight-legged test rigs.

blender -b -t 2 --python-exit-code 1 -P tests/phase_f_many_legs.py
"""
from pathlib import Path
import sys

import bpy
import numpy as np
from scipy.spatial import ConvexHull

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from globberator import baker
from globberator.cli import build, reset
from tests import rigs
from tests.phase_e_fit import evaluated_positions, tree, triangles
from tests.phase_f_bipeds import owner_indices, surface


def vertex_gap(vertices, opposing, gap):
    body, low, high = opposing
    outside = np.maximum(0, np.maximum(low - vertices, vertices - high))
    candidates = np.linalg.norm(outside, axis=1) < gap
    for point in vertices[candidates]:
        gap = min(gap, body.find_nearest(point)[3])
    return gap


def measure(pairs):
    reset()
    result = build(rigs.legged(pairs), "preview")
    rig, arm, mesh = result["rig"], result["armature"], result["parts"]
    length = rig["leg_len"]
    faces = triangles(mesh.data)
    regions, feet, neighbors = {}, {}, []
    for side in (-1, 1):
        row = sorted((leg for leg in rig["limbs"] if leg["side"] == side), key=lambda leg: leg["u"])
        names = []
        for leg in row:
            name = rig["names"][leg["bones"][-1]]
            indices = owner_indices(result, leg)
            regions[name] = indices, np.searchsorted(indices, surface(indices, faces))
            feet[name] = owner_indices(result, leg, -1)
            names.append(name)
        neighbors.extend(zip(names, names[1:]))

    contacts, travel = [], {}
    baker.bake_all(arm, ["walk"], contacts, travel)
    track = arm.animation_data.nla_tracks["walk"]
    track.mute = False
    frames = len(contacts)
    roots = np.array(travel["walk"]["samples"])[:, :3]
    anchors = {}
    min_margin = np.inf
    min_gap = np.inf
    max_slip = 0.
    support_min = len(feet)
    crossings = []
    subdivisions = 4
    for tick in range(subdivisions * frames):
        index, subframe = divmod(tick, subdivisions)
        bpy.context.scene.frame_set(index + 1, subframe=subframe / subdivisions)
        vertices = evaluated_positions(mesh)
        bounds = {}
        for name, (indices, faces) in regions.items():
            points = vertices[indices]
            bounds[name] = tree(points, faces), points.min(0), points.max(0)
        for rear, front in neighbors:
            if bounds[rear][0].overlap(bounds[front][0]):
                crossings.append((tick / (subdivisions * frames), rear, front))
            min_gap = vertex_gap(vertices[regions[rear][0]], bounds[front], min_gap)
            min_gap = vertex_gap(vertices[regions[front][0]], bounds[rear], min_gap)
        touching = []
        for name, indices in feet.items():
            lowest = indices[np.argmin(vertices[indices, 1])]
            if vertices[lowest, 1] < .01 * length:
                touching.append(vertices[lowest, [0, 2]])
            if subframe == 0:
                if name in contacts[index]["stance"]:
                    fixed, origin = anchors.setdefault(name, (lowest, vertices[lowest] + roots[index]))
                    max_slip = max(max_slip, np.linalg.norm(vertices[fixed] + roots[index] - origin) / length)
                else:
                    anchors.pop(name, None)
        support_min = min(support_min, len(touching))
        if len(touching) >= 3:
            hull = ConvexHull(touching)
            torso = evaluated_positions(result["skin"])
            center = (torso.min(0) + torso.max(0)) / 2
            margin = -max(hull.equations[:, :2] @ center[[0, 2]] + hull.equations[:, 2])
            min_margin = min(min_margin, margin / length)
    return dict(pairs=pairs, samples=subdivisions * frames, adjacent_limb_crossings=crossings,
                min_vertex_to_face_gap=float(min_gap / length), min_support=support_min, min_support_margin=float(min_margin),
                max_stance_slip=float(max_slip), stride_travel=float(np.linalg.norm(roots[-1] - roots[0]) / length))


def check(t):
    reports = []
    for pairs in (3, 4):
        report = measure(pairs)
        reports.append(report)
        t.check(not report["adjacent_limb_crossings"] and report["min_vertex_to_face_gap"] > .002,
                f"{2*pairs} legs clear neighboring skins: {report}")
        t.check(report["min_support"] >= pairs and report["min_support_margin"] > 0 and
                report["max_stance_slip"] < .01 and report["stride_travel"] > .25,
                f"{2*pairs} legs advance on planted feet around the torso: {report}")
    six, eight = reports
    t.check(six["samples"] == eight["samples"] and abs(six["stride_travel"] - eight["stride_travel"]) < .01,
            f"Fitted octopod retains the hexapod cadence and stride ({six['stride_travel']:.3f}, "
            f"{eight['stride_travel']:.3f} leg lengths)")


if __name__ == "__main__":
    from tests.suite import T
    checks = T()
    check(checks)
    if checks.failed:
        raise ValueError("\n".join(checks.failed))
