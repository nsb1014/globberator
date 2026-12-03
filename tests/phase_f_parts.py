"""Single-part articulation fixtures. Run with blender -b -t 2 -P tests/phase_f_parts.py."""
import json
import math
from pathlib import Path
import sys

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from globberator import catalog, kit, part_info
from globberator.animator import Animator, X, write_pose
from globberator.cli import build, reset
from tests import rigs
from tests.phase_e_pose import chain, family_polygons, signed_bends

CASES = ("elbow", "foot_roll", "claw_grip", "wing_fold")
FAMILIES = dict(elbow="arm_grasping", foot_roll="leg_plantigrade",
                claw_grip="arm_grasping", wing_fold="wing_feathered")


def bone(fixture, index):
    result = fixture["result"]
    return result["armature"].pose.bones[result["rig"]["names"][index]]


def group_indices(obj, name):
    group = obj.vertex_groups[name].index
    return [v.index for v in obj.data.vertices if any(w.group == group and w.weight > .9999 for w in v.groups)]


def build_fixture(case):
    """Build with production weights. Isolate one copy on its original armature for inspection."""
    reset()
    family = FAMILIES[case]
    host, _ = rigs._trunk(case, family)
    operation = {"op": "add_limb", "uid": "sample", "family": family, **catalog.get(family).hint}
    if case == "claw_grip":
        operation["tip"] = "hand_pincer"
    result = build(rigs._build(host, [operation]), "preview")
    limb = next(l for l in result["rig"]["limbs"] if not l["mirrored"])
    obj = result["parts"]
    f = dict(case=case, result=result, limb=limb, objects=[obj])
    end = bone(f, limb["bones"][-1])
    if case in ("foot_roll", "claw_grip"):
        keep = set(group_indices(obj, end.name))
        for jaw in limb["jaws"]:
            keep.update(group_indices(obj, bone(f, jaw["bone"]).name))
    else:
        keep = set(family_polygons(result, limb)[0])
    mesh = bmesh.new()
    mesh.from_mesh(obj.data)
    bmesh.ops.delete(mesh, geom=[v for v in mesh.verts if v.index not in keep], context="VERTS")
    mesh.to_mesh(obj.data)
    mesh.free()
    result["skin"].hide_render = True
    result["skin"].hide_set(True)
    bpy.context.view_layer.update()
    if case != "claw_grip":
        animator = Animator(result["rig"])
        animator.speed = animator.walk_speed
        state = next(st for st in (*animator.legs, *animator.arms, *animator.apps) if st["l"] is limb)
        state["swinging"] = False
        f.update(animator=animator, state=state)
    return f


def pose_fixture(f, phase):
    """Apply an absolute phase, from extended to flexed, heel strike to push-off, or open to closed."""
    case, limb = f["case"], f["limb"]
    if case in ("elbow", "wing_fold"):
        animator, state = f["animator"], f["state"]
        animator.G = [X(o=point.copy()) for point in animator.rest]
        animator.flag = [False] * len(animator.rest)
        targets = (animator._wing_fold(state) if case == "wing_fold" else
                   animator._state_rotations(state, "stowed"))
        identity = Matrix.Identity(3)
        rotations = [animator._mix_orientation(identity, r, phase) if r is not None else identity for r in targets]
        animator._pose_chain(state, rotations)
        animator._carry_unposed()
        write_pose(f["result"]["armature"], animator)
    else:
        frame = Matrix(limb["tip_frame"])
        if case == "claw_grip":
            jaw, = limb["jaws"]
            joint = bone(f, jaw["bone"])
            axis = frame @ Vector(jaw["axis"])
            angle = math.radians(jaw["angle"]) * (1 - phase)
            pivot = Vector()
        else:
            joint = bone(f, limb["bones"][-1])
            f["state"]["stance_t"] = phase
            angle, pivot = f["animator"]._foot_roll(f["state"])
            axis = frame @ Vector((1, 0, 0))
        local = joint.bone.matrix_local.to_3x3().inverted()
        rotation = Matrix.Rotation(angle, 4, local @ kit.to_blender(axis))
        offset = local @ kit.to_blender(pivot)
        rotation.translation = offset - rotation.to_3x3() @ offset
        joint.matrix_basis = rotation
    bpy.context.view_layer.update()


def coordinates(obj):
    evaluated = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
    return np.array([evaluated.matrix_world @ v.co for v in evaluated.data.vertices])


def run_case(case):
    f = build_fixture(case)
    obj, limb = f["objects"][0], f["limb"]
    baseline = coordinates(obj)
    edges = np.array([edge.vertices[:] for edge in obj.data.edges])
    def lengths(verts):
        return np.linalg.norm(verts[edges[:, 1]] - verts[edges[:, 0]], axis=1)
    rest_lengths = lengths(baseline)
    valid = rest_lengths > 1e-7
    end = bone(f, limb["bones"][-1])
    if case == "wing_fold":
        host = f["result"]["skin"]
        host_tree = BVHTree.FromPolygons(coordinates(host), [tuple(face.vertices) for face in host.data.polygons])
        shoulder = bone(f, limb["bones"][0]).head
        # Keep the intentionally embedded mantle and medial coverts at the shoulder
        # out of the clearance test. Track these same distal faces through the fold.
        distal = np.where(baseline[:, 0] > shoulder.x + limb["radii"][0])[0]
        distal_set = set(distal)
        distal_faces = [tuple(face.vertices) for face in obj.data.polygons
                        if all(i in distal_set for i in face.vertices)]
    if case == "foot_roll":
        # Track the actual closest sole vertices to the two authored underside landmarks.
        contact = {}
        for name in ("heel", "toe"):
            point = np.array(end.head + kit.to_blender(Vector(limb["contacts"][name])))
            contact[name] = np.linalg.norm(baseline - point, axis=1).argmin()
    if case == "claw_grip":
        # Identify the opposed distal tips in the socket's anatomical long axis.
        forward = np.array(kit.to_blender(Matrix(limb["tip_frame"]) @ Vector((0, 0, 1))))
        jaw = bone(f, limb["jaws"][0]["bone"])
        tips, gripping_surfaces = [], []
        reach = (baseline - np.array(end.head)) @ forward
        for b in (end, jaw):
            group = group_indices(obj, b.name)
            tips.append(group[np.argmax(reach[group])])
            if b == end:
                palm = set(group)
                palm_faces = [tuple(face.vertices) for face in obj.data.polygons if all(i in palm for i in face.vertices)]
            distal = {i for i in group if reach[i] >= .75 * reach[group].max()}
            faces = [tuple(face.vertices) for face in obj.data.polygons if all(i in distal for i in face.vertices)]
            gripping_surfaces.append((distal, faces))
    phases = np.linspace(0., 1., 9)
    samples = []
    for phase in phases:
        pose_fixture(f, phase)
        verts = coordinates(obj)
        scale = lengths(verts)[valid] / rest_lengths[valid]
        # Tip shells are rigid. At flexing joints check both the bulk of the
        # skin and the worst single edge, including short bevels near creases.
        p01, p99 = np.percentile(scale, (1, 99))
        rigid = case in ("claw_grip", "foot_roll")
        minimum = .35 if case == "wing_fold" else .05
        outside = ((scale.min() < .995 or scale.max() > 1.005) if rigid else
                   (scale.min() < minimum or scale.max() > 2.5 or p01 < .30 or p99 > 1.75))
        if not np.isfinite(verts).all() or outside:
            raise ValueError(f"{case} at {phase}: collapsed or overstretched mesh edge ({scale.min()}, {scale.max()})")
        sample = dict(phase=float(phase), min_edge_ratio=round(float(scale.min()), 5),
                      max_edge_ratio=round(float(scale.max()), 5),
                      p01_edge_ratio=round(float(p01), 5), p99_edge_ratio=round(float(p99), 5))
        if case == "foot_roll":
            sample.update({name + "_rise": round(float(verts[i, 2] - baseline[i, 2]), 6)
                           for name, i in contact.items()})
            sample["lowest_height_above_plate"] = round(float(verts[:, 2].min() - baseline[:, 2].min()), 6)
            index = contact["heel" if phase < .15 else "toe"]
            sample["pivot_drift"] = round(float(np.linalg.norm(verts[index] - baseline[index])), 6)
        elif case == "claw_grip":
            palm_tree = BVHTree.FromPolygons(verts, palm_faces)
            nearest, normal, _, _ = palm_tree.find_nearest(jaw.head)
            if (jaw.head - nearest).dot(normal) >= 0:
                raise ValueError(f"{case} at {phase}: jaw pivot outside the palm socket")
            trees = [BVHTree.FromPolygons(verts, faces) for _, faces in gripping_surfaces]
            sample["gripping_surface_gap"] = round(min(tree.find_nearest(verts[i])[3]
                for tree, (indices, _) in zip(trees, reversed(gripping_surfaces)) for i in indices), 6)
            if trees[0].overlap(trees[1]):
                raise ValueError(f"{case} at {phase}: opposing distal fingers intersect")
            sample["hinge_excursion_deg"] = round(math.degrees(jaw.matrix_basis.to_quaternion().angle), 3)
            sample["tip_gap"] = round(float(np.linalg.norm(verts[tips[0]] - verts[tips[1]])), 6)
            sample["fixed_tip_drift"] = round(float(np.linalg.norm(verts[tips[0]] - baseline[tips[0]])), 6)
        else:
            motion = part_info.motion(FAMILIES[case])
            if case == "elbow":
                angles = signed_bends(f["result"], limb, motion["joints"])
            else:
                # In a flank fold the wing also rotates at the shoulder and
                # twists about the spans. Measure the true 3D included bends.
                wing_tree = BVHTree.FromPolygons(verts, distal_faces)
                if wing_tree.overlap(host_tree):
                    raise ValueError(f"{case} at {phase}: distal wing intersects its torso")
                gaps = []
                for i in distal:
                    point, normal, _, gap = host_tree.find_nearest(verts[i])
                    gaps.append(gap if normal.dot(Vector(verts[i]) - point) > 0 else -gap)
                sample["distal_torso_gap"] = round(min(gaps), 6)
                if min(gaps) <= 0 or verts[:, 0].min() <= 0:
                    raise ValueError(f"{case} at {phase}: distal skin enters the host or wing crosses the midline")
                joints = chain(f["result"], limb)
                angles = [math.degrees((b - a).angle(c - b)) for a, b, c in zip(joints, joints[1:], joints[2:])]
            sample["bend_deg"] = [round(x, 3) for x in angles]
            for joint, target, measured in zip(motion["joints"], motion["states"]["stowed"]["bend"], angles):
                expected = (1 - phase) * joint["rest_bend_deg"] + phase * target
                low, high = joint["bend_deg"]
                if measured < low - .2 or measured > high + .2:
                    raise ValueError(f"{case} at {phase}: {measured:.1f} degrees outside [{low}, {high}]")
                if case == "elbow" and abs(measured - expected) > .2:
                    raise ValueError(f"{case} at {phase}: expected {expected:.1f} degrees, measured {measured:.1f}")
            sample["surface_motion_p95_over_length"] = round(float(np.percentile(
                np.linalg.norm(verts - baseline, axis=1), 95) / limb["length"]), 5)
            sample["lateral_span"] = round(float(np.ptp(verts[:, 0])), 6)
        samples.append(sample)
    first, mid, last = samples[0], samples[4], samples[-1]
    if case == "foot_roll":
        span = np.linalg.norm(baseline[contact["heel"]] - baseline[contact["toe"]])
        if (first["toe_rise"] < .12 * span or last["heel_rise"] < .17 * span or
                max(s["pivot_drift"] for s in samples) > .025 * span or
                max(abs(s["lowest_height_above_plate"]) for s in samples) > .03 * span or
                max(abs(mid[k]) for k in ("heel_rise", "toe_rise")) > .002 * span):
            raise ValueError(f"heel strike, flat stance or toe-off lost its planted contact: {samples}")
    elif case == "claw_grip":
        gaps = [s["tip_gap"] for s in samples]
        if (abs(first["hinge_excursion_deg"] - abs(limb["jaws"][0]["angle"])) > .05 or
                last["hinge_excursion_deg"] > .05 or
                last["gripping_surface_gap"] > .25 * first["gripping_surface_gap"] or
                any(a <= b for a, b in zip(gaps, gaps[1:])) or gaps[-1] > .7 * gaps[0] or
                max(s["fixed_tip_drift"] for s in samples) > .001 * gaps[0]):
            raise ValueError(f"opposed tips failed grip closure: {samples}")
    elif (last["surface_motion_p95_over_length"] < .1 or
          (case == "wing_fold" and last["lateral_span"] > .94 * first["lateral_span"])):
        raise ValueError(f"{case} surface failed to follow flexion: {samples}")
    return dict(family=FAMILIES[case], tip=limb.get("tip"), vertices=len(baseline), samples=samples)


def check(t):
    for case in CASES:
        run_case(case)
        t.check(True, f"Phase F {case} articulation")


if __name__ == "__main__":
    selected = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else CASES
    print(json.dumps({case: run_case(case) for case in selected}, indent=2))
