"""Check collisions on the actual skinned web, excluding the embedded digit spars."""
import math
import tempfile
from pathlib import Path

import bpy
import numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree
from scipy.spatial import cKDTree

from globberator import builder, export, kit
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


def check(t):
    for params in ({}, {"size": .35, "chord": .65, "thickness": 1.6},
                   {"size": 2.4, "chord": 1.4, "thickness": .65}):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        recipe, _ = rigs._trunk("bat_fold", "bat_flight_wing")
        recipe = rigs._build(recipe, [{"op": "add_limb", "uid": "wing", "family": "bat_flight_wing",
                                       "u": .6, "theta": 8, "rot": [8, -12, 6], "params": params}])
        result = builder.build(recipe, "preview")
        arm, obj, rig = result["armature"], result["parts"], result["rig"]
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
        for limb, count in zip(rig["limbs"], peak):
            t.check(count == 0, f"{limb['name']} membrane fold {params}: {count} intersecting triangle pairs")
        if not params:
            _check_glb(t, result)
