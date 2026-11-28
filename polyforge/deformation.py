"""Check surface strain and unexpected shell contacts in evaluated baked clips."""

from itertools import combinations

import bpy
import numpy as np
from mathutils.bvhtree import BVHTree
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components


def _geometry(obj, depsgraph):
    evaluated = obj.evaluated_get(depsgraph)
    mesh = evaluated.data
    coords = np.empty(len(mesh.vertices) * 3, dtype=np.float32)
    mesh.vertices.foreach_get("co", coords)
    matrix = np.asarray(evaluated.matrix_world)
    points = coords.reshape(-1, 3) @ matrix[:3, :3].T + matrix[:3, 3]
    if not np.isfinite(points).all():
        raise ValueError(f"{obj.name} has non-finite evaluated geometry")
    return mesh, points


def _shells(obj, mesh, edges, object_index):
    links = coo_matrix((np.ones(len(edges)), (edges[:, 0], edges[:, 1])),
                       shape=(len(mesh.vertices),) * 2)
    _, labels = connected_components(links, directed=False)
    mesh.calc_loop_triangles()
    triangles = np.empty((len(mesh.loop_triangles), 3), dtype=np.int32)
    mesh.loop_triangles.foreach_get("vertices", triangles.ravel())
    owners = labels[triangles[:, 0]]
    for component in np.unique(owners):
        faces = triangles[owners == component]
        vertices, local = np.unique(faces, return_inverse=True)
        groups = set()
        for index in vertices:
            influences = mesh.vertices[int(index)].groups
            if influences:
                groups.add(max(influences, key=lambda group: group.weight).group)
        name = f"{obj.name} shell {component + 1}"
        if len(groups) == 1:
            (index,) = groups
            name += f" ({obj.vertex_groups[index].name})"
        yield (name, object_index, vertices, local.reshape(-1, 3).tolist())


def _contacts(shells, coordinates):
    bounds = []
    for _, index, vertices, _ in shells:
        points = coordinates[index][vertices]
        bounds.append((points.min(axis=0), points.max(axis=0)))
    trees, touching = {}, set()
    for a, b in combinations(range(len(shells)), 2):
        lo_a, hi_a = bounds[a]
        lo_b, hi_b = bounds[b]
        if np.any(hi_a < lo_b) or np.any(hi_b < lo_a):
            continue
        for key in (a, b):
            if key not in trees:
                _, index, vertices, faces = shells[key]
                trees[key] = BVHTree.FromPolygons(coordinates[index][vertices].tolist(),
                                                  faces, all_triangles=True)
        if trees[a].overlap(trees[b]):
            touching.add((a, b))
    return touching


def inspect_clips(arm, tracks):
    """Sample the skinned Blender meshes with each NLA track active in isolation."""
    objects = [obj for obj in arm.children if obj.type == "MESH" and len(obj.data.vertices)
               and any(mod.type == "ARMATURE" and mod.object == arm for mod in obj.modifiers)]
    if not objects or not tracks:
        return {}
    scene = bpy.context.scene
    depsgraph = bpy.context.evaluated_depsgraph_get()
    frame, subframe = scene.frame_current, scene.frame_subframe
    pose_position = arm.data.pose_position
    animation = arm.animation_data
    track_states = [(track, track.mute) for track in animation.nla_tracks]
    action = animation.action
    action_slot = getattr(animation, "action_slot", None)
    try:
        animation.action = None
        for track, _ in track_states:
            track.mute = True
        arm.data.pose_position = "REST"
        depsgraph.update()
        rest, edges, lengths, shells = [], [], [], []
        for index, obj in enumerate(objects):
            mesh, points = _geometry(obj, depsgraph)
            links = np.empty((len(mesh.edges), 2), dtype=np.int32)
            mesh.edges.foreach_get("vertices", links.ravel())
            base = np.linalg.norm(points[links[:, 0]] - points[links[:, 1]], axis=1)
            # Tiny edges from triangulation/remeshing can inflate ratios.
            measurable = base > max(1e-8, np.linalg.norm(np.ptp(points, axis=0)) * .0005)
            rest.append(points)
            edges.append(links[measurable])
            lengths.append(base[measurable])
            shells.extend(_shells(obj, mesh, links, index))
        rest_contacts = _contacts(shells, rest)
        arm.data.pose_position = "POSE"
        report = {}
        for track in tracks:
            track.mute = False
            start, end = track.strips[0].frame_start, track.strips[-1].frame_end
            frames = sorted(set(round(value) for value in np.linspace(start, end, 9)))
            minima = [np.ones_like(base) for base in lengths]
            maxima = [np.ones_like(base) for base in lengths]
            new_contacts, lost_contacts = {}, {}
            for sample in frames:
                scene.frame_set(sample)
                posed = [_geometry(obj, depsgraph)[1] for obj in objects]
                for i, (points, links, base) in enumerate(zip(posed, edges, lengths)):
                    if len(points) != len(rest[i]):
                        raise ValueError(f"{objects[i].name} changed vertex count during {track.name}")
                    ratio = np.linalg.norm(points[links[:, 0]] - points[links[:, 1]], axis=1) / base
                    minima[i] = np.minimum(minima[i], ratio)
                    maxima[i] = np.maximum(maxima[i], ratio)
                contacts = _contacts(shells, posed)
                for pair in contacts - rest_contacts:
                    new_contacts.setdefault(pair, sample)
                for pair in rest_contacts - contacts:
                    lost_contacts.setdefault(pair, sample)
            track.mute = True
            low, high = np.concatenate(minima), np.concatenate(maxima)
            def describe(contacts):
                return [{"shells": [shells[a][0], shells[b][0]], "first_frame": sample}
                        for (a, b), sample in sorted(contacts.items())]

            report[track.name] = {
                "sample_frames": frames,
                "min_edge_ratio": round(float(low.min(initial=1)), 4),
                "max_edge_ratio": round(float(high.max(initial=1)), 4),
                "compressed_edges": int(np.count_nonzero(low < .35)),
                "stretched_edges": int(np.count_nonzero(high > 2)),
                "new_shell_contacts": describe(new_contacts),
                "lost_shell_contacts": describe(lost_contacts),
            }
        return report
    finally:
        arm.data.pose_position = pose_position
        for track, mute in track_states:
            track.mute = mute
        animation.action = action
        if action_slot is not None:
            animation.action_slot = action_slot
        scene.frame_set(frame, subframe=subframe)


def flagged_clips(report):
    return [clip for clip, metrics in report.items()
            if any(metrics[key] for key in ("compressed_edges", "stretched_edges",
                                            "new_shell_contacts", "lost_shell_contacts"))]
