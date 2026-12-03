"""Measure both wrists in a reimported humanoid GLB's grasp action."""
import math

import bpy
import numpy as np
from mathutils.bvhtree import BVHTree
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components

from globberator import pose_probes


def check_wrist_surfaces(arm, rig):
    arm.animation_data.action = None
    grasp = arm.animation_data.nla_tracks["grasp"]
    for track in arm.animation_data.nla_tracks:
        track.mute = track != grasp
    pose_probes.activate_track(arm, grasp)
    scene = bpy.context.scene
    for limb in rig["limbs"]:
        if limb.get("family") != "arm_grasping" or limb["tip"] != "hand_basic":
            continue
        names = rig["names"]
        wrist_name = names[limb["bones"][-1]]
        obj = next(o for o in scene.objects if o.type == "MESH" and o.vertex_groups.get(wrist_name))
        owners = {names[b] for b in (*limb["bones"], *limb.get("joint_support", ()))}
        owners.update(names[j["bone"]] for j in limb["jaws"])
        groups = {g.index for g in obj.vertex_groups if g.name in owners}
        owned = np.asarray([any(g.group in groups and g.weight > .01 for g in v.groups)
                            for v in obj.data.vertices])
        obj.data.calc_loop_triangles()
        faces = np.array([tuple(f.vertices) for f in obj.data.loop_triangles])
        vertices, triangles = np.unique(faces[owned[faces].all(axis=1)], return_inverse=True)
        triangles = triangles.reshape(-1, 3)
        edges = np.concatenate([triangles[:, [i, (i + 1) % 3]] for i in range(3)])
        count, _ = connected_components(
            coo_matrix((np.ones(len(edges)), edges.T), shape=(len(vertices),) * 2), directed=False)
        assert count == 1, (wrist_name, "separate hand and forearm", count)
        radius = limb["radii"][-1]
        for frame in (1, 20, 34):
            scene.frame_set(frame)
            mesh = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
            tree = BVHTree.FromPolygons([mesh.matrix_world @ mesh.data.vertices[i].co for i in vertices],
                                        triangles.tolist(), all_triangles=True)

            def head(name):
                return arm.matrix_world @ arm.pose.bones[name].head

            wrist = head(wrist_name)
            knuckles = [head(limb["name"] + "_" + digit) for digit in ("little", "index")]
            axis = ((knuckles[0] + knuckles[1]) * .5 - wrist).normalized()
            u = axis.orthogonal().normalized()
            v = axis.cross(u)
            for k in range(16):
                angle = math.tau * k / 16
                direction = u * math.cos(angle) + v * math.sin(angle)
                previous = None
                for j in range(-14, 15):
                    # Follow the outer contour at five percent of a wrist radius
                    # per step. Each line must enter once and exit once.
                    center = wrist + axis * (j * .05 * radius)
                    start = center + direction * (2.1 * radius)
                    hits = []
                    for _ in range(3):
                        p, normal, _, _ = tree.ray_cast(start, -direction, 4.3 * radius)
                        if p is None or (p - center).dot(direction) < -2.1 * radius:
                            break
                        hits.append(((p - center).dot(direction), normal.dot(direction)))
                        start = p - direction * (.0001 * radius)
                    assert len(hits) == 2 and hits[0][1] > 0 > hits[1][1], (wrist_name, frame, hits)
                    outer = hits[0][0]
                    if previous is not None:
                        assert abs(outer - previous) < .11 * radius, (wrist_name, frame, j)
                    previous = outer
