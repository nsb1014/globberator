"""Check collisions on the actual skinned web, excluding the embedded digit spars."""
import math
import tempfile
from pathlib import Path

import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector
from mathutils.bvhtree import BVHTree
from scipy.spatial import cKDTree

from globberator import builder, export, kit
from globberator.animator import Animator, write_pose
from tests import rigs


def membrane_faces(obj, names):
    groups = {obj.vertex_groups[name].index for name in names}
    indices = {v.index for v in obj.data.vertices if any(g.group in groups for g in v.groups)}
    adjacent = {i: set() for i in indices}
    for edge in obj.data.edges:
        a, b = edge.vertices
        if a in indices and b in indices:
            adjacent[a].add(b)
            adjacent[b].add(a)
    components = []
    while indices:
        queue = [indices.pop()]
        component = set(queue)
        while queue:
            more = adjacent[queue.pop()] & indices
            indices.difference_update(more)
            component.update(more)
            queue.extend(more)
        components.append(component)
    web = max(components, key=len)
    obj.data.calc_loop_triangles()
    return [tuple(f.vertices) for f in obj.data.loop_triangles if f.vertices[0] in web]


def intersections(points, faces):
    tree = BVHTree.FromPolygons(points, faces, all_triangles=True)
    return sum(a < b and not any(v in faces[b] for v in faces[a]) for a, b in tree.overlap(tree))


def pose(arm, rig, limb, fraction):
    joints = [Vector(v) for v in limb["joints"]]
    spans = [b - a for a, b in zip(joints, joints[1:])]
    for i, (a, b, bounds) in enumerate(zip(spans, spans[1:], limb["joint_limits"]), 1):
        bone = arm.pose.bones[rig["names"][limb["bones"][i]]]
        axis = bone.bone.matrix_local.to_3x3().inverted() @ kit.to_blender(a.cross(b).normalized())
        target = bounds[0 if fraction < 0 else 1]
        angle = abs(fraction) * (math.radians(target) - a.angle(b))
        bone.matrix_basis = Matrix.Rotation(angle, 4, axis)


def _world_points(obj):
    bpy.context.view_layer.update()
    evaluated = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
    return np.array([evaluated.matrix_world @ v.co for v in evaluated.data.vertices])


def _check_glb(t, result):
    arm, rig = result["armature"], result["rig"]
    scene = bpy.context.scene
    scene.frame_end = 21
    for frame in range(1, 22):
        for limb in rig["limbs"]:
            pose(arm, rig, limb, (frame - 1) / 20)
            for i in limb["bones"][1:-1]:
                arm.pose.bones[rig["names"][i]].keyframe_insert("rotation_quaternion", frame=frame)
    action = arm.animation_data.action
    arm.animation_data.action = None
    track = arm.animation_data.nla_tracks.new()
    track.name = "Fold sweep"
    track.strips.new(track.name, 1, action)
    reference = {}
    for frame in (1, 6, 11, 16, 21):
        scene.frame_set(frame)
        reference[frame] = _world_points(result["parts"])
    scene.frame_set(1)
    with tempfile.TemporaryDirectory() as directory:
        path = str(Path(directory) / "bat.glb")
        export.export(result, path)
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.ops.import_scene.gltf(filepath=path)
    arm = next(o for o in bpy.context.scene.objects if o.type == "ARMATURE")
    mesh = next(o for o in bpy.context.scene.objects if o.type == "MESH" and "_parts" in o.name)
    track = next(track for track in arm.animation_data.nla_tracks if track.name == "Fold sweep")
    track.mute = False
    error = 0.0
    for frame, expected in reference.items():
        bpy.context.scene.frame_set(frame)
        actual = _world_points(mesh)
        # glTF splits vertices at normal seams, so compare both point clouds.
        error = max(error, cKDTree(actual).query(expected)[0].max(), cKDTree(expected).query(actual)[0].max())
    t.check(error < 5e-5, f"animated GLB preserves the bat wing fold (maximum vertex distance {error:.6f} m)")


def _check_finger_seams(t, arm, obj, rig, limb, surface, points):
    """Track the actual folded skin on four digit seams, from midshaft to tip."""
    indices = {i for face in surface for i in face}
    tips, rest_tips = [], []
    worst, count = 0.0, 0
    for bone_index in limb["finger_guides"][::2]:
        name = rig["names"][bone_index]
        group = obj.vertex_groups[name].index
        bone = arm.pose.bones[name]
        root = bone.bone.head_local
        deform = bone.matrix @ bone.bone.matrix_local.inverted()
        seam = [i for i in indices if any(w.group == group and w.weight > .97 for w in obj.data.vertices[i].groups)]
        if not seam:
            continue
        distances = {i: (obj.data.vertices[i].co - root).length for i in seam}
        tip = max(seam, key=distances.get)
        for fraction in (.45, .75, .95):
            i = min(seam, key=lambda i: abs(distances[i] / bone.bone.length - fraction))
            if abs(distances[i] / bone.bone.length - fraction) < .10:
                count += 1
                worst = max(worst, (points[i] - deform @ obj.data.vertices[i].co).length / limb["length"])
        tips.append(points[tip] - bone.head)
        rest_tips.append(obj.data.vertices[tip].co - root)
    t.check(count == 12 and worst < .01,
            f"{limb['name']} skin follows {count}/12 finger landmarks, peak error {worst:.4f} wing lengths")
    aperture = tips[0].angle(tips[-1]) / rest_tips[0].angle(rest_tips[-1]) if len(tips) == 4 else 1
    t.check(.15 < aperture < .60, f"{limb['name']} folded finger fan retains {aperture:.1%} of its open angle")


def _check_mounted_motion(t):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    result = builder.build(rigs.metaball_flyer(), "preview")
    rig, arm, obj = result["rig"], result["armature"], result["parts"]
    surfaces = [membrane_faces(obj, [rig["names"][i] for i in limb["membrane_guides"]])
                for limb in rig["limbs"] if limb.get("membrane_guides")]
    t.check(len(surfaces) == 2, "mounted bat has two skinned wing membranes")
    for clip in ("idle", "walk", "run", "hop", "fly", "glide"):
        animator = Animator(rig)
        animator.play(clip)
        peak = 0
        wrist_offset = 0.0
        for _ in range(8):
            animator.step(animator.cycle_length() / 8)
            write_pose(arm, animator)
            bpy.context.view_layer.update()
            mesh = obj.evaluated_get(bpy.context.evaluated_depsgraph_get()).data
            points = [v.co.copy() for v in mesh.vertices]
            if clip in ("idle", "walk"):
                for limb in rig["limbs"]:
                    if limb.get("finger_guides"):
                        shoulder, _, wrist = [arm.pose.bones[rig["names"][i]].head for i in limb["bones"][:3]]
                        wrist_offset = max(wrist_offset, abs(wrist.x - shoulder.x) / limb["length"])
            for surface in surfaces:
                peak = max(peak, intersections(points, surface))
        if clip in ("idle", "walk"):
            t.check(wrist_offset < .15, f"mounted bat {clip} wrist stays within {wrist_offset:.3f} wing lengths of flank laterally")
        t.check(peak == 0, f"mounted bat {clip} membrane: {peak} intersecting triangle pairs")


def _check_fold_binding(t, arm, rig):
    """Each finger's fold constraint reads keyed rotations, through a slot where Blender has them.

    Blender 5 picks the constraint's slot automatically. If that ever stops happening
    the wing silently stops folding, so name the binding before measuring the fold.
    """
    for limb in rig["limbs"]:
        for index in limb["finger_guides"]:
            name = rig["names"][index]
            constraint = arm.pose.bones[name].constraints["Gather membrane along finger spars"]
            action = constraint.action
            slotted = hasattr(constraint, "action_slot")
            slot = constraint.action_slot if slotted else None
            if slotted:
                bags = [bag for layer in action.layers for strip in layer.strips
                        for bag in strip.channelbags if slot and bag.slot_handle == slot.handle]
                curves = [curve for bag in bags for curve in bag.fcurves]
            else:
                curves = list(action.fcurves)
            keyed = [c for c in curves if c.data_path == arm.pose.bones[name].path_from_id("rotation_quaternion")]
            moving = any(max(k.co.y for k in c.keyframe_points) - min(k.co.y for k in c.keyframe_points) > 1e-4
                         for c in keyed)
            linear = all(k.interpolation == "LINEAR" for c in keyed for k in c.keyframe_points)
            t.check((slot is not None or not slotted) and len(keyed) == 4 and moving and linear,
                    f"{limb['name']} {name} fold constraint reads its linear keyed rotation"
                    + (f" through slot {slot.identifier}" if slot else ""))


def check(t):
    for params in ({}, {"size": .35, "chord": .65, "thickness": 1.6},
                   {"size": 2.4, "chord": 1.4, "thickness": .65}):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        recipe, _ = rigs._trunk("bat_fold", "bat_flight_wing")
        recipe = rigs._build(recipe, [{"op": "add_limb", "uid": "wing", "family": "bat_flight_wing",
                                       "u": .6, "theta": 8, "rot": [8, -12, 6], "params": params}])
        result = builder.build(recipe, "preview")
        arm, obj, rig = result["armature"], result["parts"], result["rig"]
        _check_fold_binding(t, arm, rig)
        faces = [membrane_faces(obj, [rig["names"][i] for i in limb["membrane_guides"]])
                 for limb in rig["limbs"]]
        peak = [0] * len(faces)
        for fraction in [-1, -.5, *(i / 20 for i in range(21))]:
            for limb in rig["limbs"]:
                pose(arm, rig, limb, fraction)
            bpy.context.view_layer.update()
            mesh = obj.evaluated_get(bpy.context.evaluated_depsgraph_get()).data
            points = [v.co.copy() for v in mesh.vertices]
            for i, surface in enumerate(faces):
                peak[i] = max(peak[i], intersections(points, surface))
        # At full closure measure the skin in wing-local coordinates. A web
        # rotated upright can pass every self-intersection check.
        for limb, surface in zip(rig["limbs"], faces):
            dorsal = Euler([math.radians(a) for a in limb["rot"]], "ZXY").to_matrix() @ Vector((0, 1, 0))
            if limb["mirrored"]:
                dorsal.x *= -1
            dorsal = kit.to_blender(dorsal)
            heights = [points[i].dot(dorsal) for i in {i for face in surface for i in face}]
            depth = (max(heights) - min(heights)) / limb["length"]
            _check_finger_seams(t, arm, obj, rig, limb, surface, points)
            t.check(depth < .10, f"{limb['name']} folded web depth is {depth:.3f} extended chain lengths")
        for limb, count in zip(rig["limbs"], peak):
            t.check(count == 0, f"{limb['name']} membrane fold {params}: {count} intersecting triangle pairs")
        if not params:
            _check_glb(t, result)
    _check_mounted_motion(t)
