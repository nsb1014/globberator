"""Check that the mounted bare foot stays inside the shin during toe-off."""
import bpy
import numpy as np
from mathutils.bvhtree import BVHTree
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components

from globberator import pose_probes


def check_ankle_surfaces(arm, rig):
    scene = bpy.context.scene
    arm.animation_data.action = None
    track = arm.animation_data.nla_tracks["run"]
    for other in arm.animation_data.nla_tracks:
        other.mute = other != track
    pose_probes.activate_track(arm, track)
    for limb in rig["limbs"]:
        if limb.get("family") != "leg_plantigrade" or limb["tip"] != "foot_plantigrade":
            continue
        hip, shin, foot = [rig["names"][bone] for bone in limb["bones"]]
        obj = next(o for o in scene.objects if o.type == "MESH" and o.name.endswith("_parts")
                   and o.vertex_groups.get(foot))
        mesh = obj.data
        mesh.calc_loop_triangles()
        faces = np.array([tuple(t.vertices) for t in mesh.loop_triangles])
        edges = np.array([tuple(edge.vertices) for edge in mesh.edges])
        _, shell = connected_components(coo_matrix((np.ones(len(edges)), edges.T),
                                                   shape=(len(mesh.vertices),) * 2), directed=False)

        def component(bone):
            group = obj.vertex_groups[bone].index
            return {shell[v.index] for v in mesh.vertices
                    if any(g.group == group and g.weight > .8 for g in v.groups)}

        leg_shell, = component(hip) & component(shin)
        foot_shell, = component(foot) - {leg_shell}
        leg_vertices, local_faces = np.unique(faces[shell[faces[:, 0]] == leg_shell], return_inverse=True)
        triangles = local_faces.reshape(-1, 3).tolist()
        foot_vertices = np.flatnonzero(shell == foot_shell)
        ankle = arm.matrix_world @ arm.data.bones[foot].head_local
        heights = np.array([(obj.matrix_world @ mesh.vertices[i].co).z - ankle.z for i in foot_vertices])
        cuff = foot_vertices[heights > .8 * heights.max()]
        assert len(cuff) >= 3, (foot, "missing upper cuff")
        for frame in (1, 5, 10, 15, 19):
            scene.frame_set(frame)
            posed = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
            positions = [posed.matrix_world @ v.co for v in posed.data.vertices]
            tree = BVHTree.FromPolygons([positions[i] for i in leg_vertices], triangles, all_triangles=True)
            for i in cuff:
                point, normal, _, _ = tree.find_nearest(positions[i])
                assert (positions[i] - point).dot(normal) <= 1e-6, (foot, frame, i)
