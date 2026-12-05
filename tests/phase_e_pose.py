"""Check mounted default and reference poses on the evaluated limb meshes.

blender -b -t 2 --python-exit-code 1 -P tests/phase_e_pose.py -- /tmp/pose-e
"""
import json
import math
from pathlib import Path
import sys

import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from globberator import catalog, kit, part_info, render
from globberator.cli import build, objs, pose_at, reset
from globberator.animator import Animator
from tests import rigs
from tools.review_limbs import fixture


# Local segment directions from the limb cards, expressed in anatomical part coordinates.
# Include every change of direction that distinguishes the intended default pose.
DIRECTIONS = {
    "leg_plantigrade": [(0, "-Y+Z"), (1, "-Y-Z")],
    "leg_digitigrade": [(0, "-Y+Z"), (1, "-Y-Z"), (2, "-Y+Z")],
    "leg_jumping": [(0, "+X+Z"), (1, "-Y-Z"), (2, "-Y+Z")],
    "leg_bird": [(0, "-Y+Z"), (1, "-Y-Z"), (2, "-Y+Z")],
    "leg_sprawling": [(0, "+X"), (1, "+X-Y")],
    "leg_arthropod": [(0, "+X"), (1, "+X+Y"), (2, "-Y"), (3, "-Y")],
    "arm_grasping": [(0, "-Y"), (1, "-Y+Z")],
    "arm_hydrostatic": [(0, "+X"), (-1, "-X")],
    "pincer_limb": [(0, "+X"), (1, "+X-Y"), (2, "+X")],
    "wing_feathered": [(0, "+X-Z"), (1, "+X"), (2, "+X-Z")],
    "bat_flight_wing": [(0, "+X-Z"), (1, "+X+Z"), (2, "+X")],
    "avian_swim_flipper": [(0, "+X"), (1, "+X-Z")],
    "tail_flexible": [(0, "-Z"), (-1, "-Z")],
    "tail_segmented": [(0, "+Y-Z"), (-1, "+Z")],
    "seahorse_grasping_tail": [(0, "-Y"), (4, "+Y"), (-1, "-Y")],
}


def family_polygons(result, limb):
    """Weights identify each copy, including its mounted tip and membrane auxiliaries."""
    arm = result["armature"]
    names = result["rig"]["names"]
    root = arm.data.bones[names[limb["bones"][0]]]
    owners = {b.name for b in (root, *root.children_recursive)}
    owners.update(names[i] for i in limb.get("membrane_guides", ()))
    obj = result["parts"]
    groups = {g.index for g in obj.vertex_groups if g.name in owners}
    vertices = {v.index for v in obj.data.vertices if any(w.group in groups and w.weight > 0 for w in v.groups)}
    faces = [tuple(p.vertices) for p in obj.data.polygons if all(i in vertices for i in p.vertices)]
    return sorted(vertices), faces


def chain(result, limb):
    bones = result["armature"].pose.bones
    names = result["rig"]["names"]
    return [bones[names[b]].head.copy() for b in limb["bones"]]


def target_pose(result, limb, joints, bends):
    for joint, bend in zip(joints, bends):
        bone = result["armature"].pose.bones[result["rig"]["names"][limb["bones"][joint["at"]]]]
        axis = Vector(joint["bend_axis"] or joint["axis"])
        if limb["mirrored"]:
            axis = Vector((axis.x, -axis.y, -axis.z))
        local_axis = bone.bone.matrix_local.to_3x3().inverted() @ kit.to_blender(axis)
        bone.matrix_basis = Matrix.Rotation(math.radians(bend - joint["rest_bend_deg"]), 4, local_axis)


def signed_bends(result, limb, joints):
    positions = chain(result, limb)
    angles = []
    for joint in joints:
        i = joint["at"]
        before = (positions[i] - positions[i - 1]).normalized()
        after = (positions[i + 1] - positions[i]).normalized()
        axis = Vector(joint["bend_axis"] or joint["axis"])
        if limb["mirrored"]:
            axis = Vector((axis.x, -axis.y, -axis.z))
        parent = result["armature"].pose.bones[result["rig"]["names"][limb["bones"][i - 1]]]
        axis = (parent.matrix @ parent.bone.matrix_local.inverted()).to_3x3() @ kit.to_blender(axis)
        angles.append(math.degrees(math.atan2(axis.dot(before.cross(after)), before.dot(after))))
    return angles


def recipe_vector(vector):
    return Vector((vector.x, vector.z, -vector.y))


def check_direction(part_id, positions):
    spans = [recipe_vector(b - a) for a, b in zip(positions, positions[1:])]
    for i, signs in DIRECTIONS[part_id]:
        for sign, axis in zip(signs[::2], signs[1::2]):
            value = spans[i]["XYZ".index(axis)]
            if value * (1 if sign == "+" else -1) <= 0:
                raise ValueError(f"{part_id} segment {i} violates {sign}{axis}")
    return [list(np.round(span.normalized(), 4)) for span in spans]


def points(obj):
    dg = bpy.context.evaluated_depsgraph_get()
    evaluated = obj.evaluated_get(dg)
    return [evaluated.matrix_world @ v.co for v in evaluated.data.vertices]


def freeze_meshes(result):
    """Save evaluated reference geometry so each view can share one camera across poses."""
    snapshots = []
    graph = bpy.context.evaluated_depsgraph_get()
    for obj in objs(result):
        evaluated = obj.evaluated_get(graph)
        mesh = bpy.data.meshes.new_from_object(evaluated)
        snapshot = bpy.data.objects.new("reference", mesh)
        bpy.context.collection.objects.link(snapshot)
        snapshot.matrix_world = evaluated.matrix_world.copy()
        snapshot.hide_render = True
        snapshots.append(snapshot)
    return snapshots


def reference_views(result, poses, part_id, output):
    if part_id in ("wing_feathered", "bat_flight_wing"):
        pose_at(result, None)
        poses["grounded"] = freeze_meshes(result)
    for obj in objs(result):
        obj.hide_render = True
    camera = render.setup(size=256)
    combined = [ob for snapshot in poses.values() for ob in snapshot]
    for view, angles in (("front", (0, 0)), ("side", (90, 0)), ("top", (0, 90))):
        render.clay_camera(camera, combined, *angles)
        for name, snapshot in poses.items():
            for ob in snapshot:
                ob.hide_render = False
            render.render(str(output / f"{part_id}_{name}_{view}.png"))
            for ob in snapshot:
                ob.hide_render = True


def arm_leg_clearance(result, limbs, ownership, verts):
    """Check the hanging hand and arm against the leg on the same side."""
    gaps = []
    intersections = 0
    for limb, (arm_indices, arm_faces) in zip(limbs, ownership):
        leg = next(other for other in result["rig"]["limbs"]
                   if other.get("family") == "leg_plantigrade" and other["mirrored"] == limb["mirrored"])
        leg_indices, leg_faces = family_polygons(result, leg)
        thigh_tree = BVHTree.FromPolygons(verts, leg_faces)
        arm_tree = BVHTree.FromPolygons(verts, arm_faces)
        intersections += len(arm_tree.overlap(thigh_tree))
        gaps.extend(thigh_tree.find_nearest(verts[i])[3] for i in arm_indices)
        gaps.extend(arm_tree.find_nearest(verts[i])[3] for i in leg_indices)
    return {"arm_leg_surface_intersections": intersections, "arm_leg_sampled_gap": round(min(gaps), 6)}


def straight_hinge_reference(part, recipe):
    """Exercise the runtime's stowed rotation on an off-axis mount and its mirror."""
    reset()
    angles = (22, 17, -31)
    source = rigs._build(recipe, [{"op": "set_limb", "uid": recipe["limbs"][0]["uid"], "rot": angles}])
    animator = Animator(build(source, "preview")["rig"])
    joint = part_info.motion(part.id)["joints"][-1]
    basis = Euler([math.radians(a) for a in angles], "ZXY").to_matrix()
    axis = basis @ Vector(joint["axis"])
    axis_errors = []
    for state in animator.legs:
        expected = Vector((axis.x, -axis.y, -axis.z)) if state["l"]["mirrored"] else axis
        rotation = animator._state_rotations(state, "stowed")[joint["at"]]
        axis_errors.append(math.degrees(rotation.to_quaternion().axis.angle(expected)))
    return round(max(axis_errors), 4)


def check_family(part, output=None):
    reset()
    recipe = fixture(part)
    result = build(recipe)
    limbs = [l for l in result["rig"]["limbs"] if l.get("family") == part.id]
    single = part.symmetry in ("center", "centre")
    if not limbs or len(limbs) != (1 if single else 2 * len({l["uid"] for l in limbs})):
        raise ValueError(f"{part.id} has an unexpected number of limb copies")
    motion = part_info.motion(part.id)
    joints = motion["joints"]
    rest = [j["rest_bend_deg"] for j in joints]
    stowed = motion["states"]["stowed"]
    poses = {"rest": rest,
             "minimum": [j["bend_deg"][0] for j in joints],
             "maximum": [j["bend_deg"][1] for j in joints],
             "stowed": stowed["bend"] if isinstance(stowed, dict) else rest}
    bpy.context.view_layer.update()
    torso = result["skin"]
    trunk = BVHTree.FromPolygons(points(torso), [tuple(p.vertices) for p in torso.data.polygons])
    ownership = [family_polygons(result, l) for l in limbs]
    report = {"rest_unit_directions_xyz": check_direction(part.id, chain(result, limbs[0])),
              "copies": len(limbs), "poses": {}}
    family_indices = sorted({i for indices, _ in ownership for i in indices})
    baseline = np.array(points(result["parts"]))[family_indices]
    root_depths = []
    for limb in limbs:
        root = chain(result, limb)[0]
        nearest, normal, _, distance = trunk.find_nearest(root)
        inward = 1 if normal.dot(root - nearest) < 0 else -1
        root_depths.append(round(inward * distance / limb["radii"][0], 4))
        if single and abs(root.x) > 1e-5:
            raise ValueError(f"{part.id} centerline mount is off the midline")
    report["authored_pivot_inset"] = part.root_inset
    report["pivot_depth_in_root_radii"] = root_depths
    snapshots = {}
    for name, bends in poses.items():
        for limb in limbs:
            target_pose(result, limb, joints, bends)
        bpy.context.view_layer.update()
        verts = points(result["parts"])
        if not np.isfinite(verts).all():
            raise ValueError(f"{part.id} {name} has a nonfinite skinned vertex")
        errors, seats, margin, crossings = [], [], [], []
        for limb, (indices, faces) in zip(limbs, ownership):
            measured = signed_bends(result, limb, joints)
            errors.extend(abs((a - b + 180) % 360 - 180) for a, b in zip(measured, bends))
            root = chain(result, limb)[0]
            proximal = {i for i in indices if (verts[i] - root).length <= 2 * limb["radii"][0]}
            root_faces = [f for f in faces if any(i in proximal for i in f)]
            seats.append(len(trunk.overlap(BVHTree.FromPolygons(verts, root_faces))))
            if not single and name == "rest":
                # Buried skin at a broad wing/flank seam legitimately shares the midline.
                side = -1 if limb["mirrored"] else 1
                exposed = []
                for i in indices:
                    nearest, normal, _, _ = trunk.find_nearest(verts[i])
                    if normal.dot(verts[i] - nearest) > 0:
                        exposed.append(side * verts[i].x)
                margin.append(min(exposed))
                crossings.append(sum(x < -1e-5 * limb["length"] for x in exposed))
        excursion = np.linalg.norm(np.array(verts)[family_indices] - baseline, axis=1).max() / limbs[0]["length"]
        metrics = {"target_bends_deg": bends,
                   "peak_surface_motion_over_length": round(excursion, 6),
                   "max_joint_error_deg": round(max(errors), 4),
                   "proximal_host_face_pairs": seats}
        if part.id == "arm_grasping" and name == "rest":
            metrics.update(arm_leg_clearance(result, limbs, ownership, verts))
        if margin:
            metrics.update(min_exposed_medial_x=round(min(margin), 6), exposed_crossing_vertices=sum(crossings))
        report["poses"][name] = metrics
        if output and name in ("rest", "stowed"):
            snapshots[name] = freeze_meshes(result)
    if output:
        reference_views(result, snapshots, part.id, output)
    if part.id == "leg_arthropod":
        report["rotated_runtime_hinge_error_deg"] = straight_hinge_reference(part, recipe)
    return report


def validate(report):
    if any(abs(depth - report["authored_pivot_inset"]) > .05 for depth in report["pivot_depth_in_root_radii"]):
        return "pivot depth differs from the authored mount by more than 5% of its radius"
    if report.get("rotated_runtime_hinge_error_deg", 0) > .05:
        return "runtime stow uses a different tarsal axis on a rotated or mirrored mount"
    neutral = report["poses"]["rest"]["target_bends_deg"]
    for name, metrics in report["poses"].items():
        if metrics["target_bends_deg"] != neutral and metrics["peak_surface_motion_over_length"] < 1e-5:
            return f"{name} bends the armature without moving its skinned surface"
        if metrics["max_joint_error_deg"] > .15:
            return f"{name} misses signed bend by {metrics['max_joint_error_deg']} degrees"
        if not all(metrics["proximal_host_face_pairs"]):
            return f"{name} disjoint host at root"
        if metrics.get("arm_leg_surface_intersections", 0):
            return "the resting arm intersects the ipsilateral leg"
        if metrics.get("exposed_crossing_vertices", 0):
            return f"{name} crosses the sagittal plane"
    return None


def check(t):
    for part in catalog.PARTS:
        if part.attach == "limb":
            issue = validate(check_family(part))
            t.check(not issue, f"{part.id} mounted pose and elbow/knee direction: {issue or 'passed'}")


if __name__ == "__main__":
    out, *selected = sys.argv[sys.argv.index("--") + 1:]
    output = Path(out).resolve()
    output.mkdir(parents=True, exist_ok=True)
    failures = []
    for part in catalog.PARTS:
        if part.attach != "limb" or (selected and part.id not in selected):
            continue
        report = check_family(part, output)
        (output / f"{part.id}.json").write_text(json.dumps(report, indent=2, default=lambda v: v.tolist()) + "\n")
        issue = validate(report)
        print(part.id, issue or "passed", flush=True)
        if issue:
            failures.append(f"{part.id}: {issue}")
    if failures:
        raise ValueError("\n".join(failures))
