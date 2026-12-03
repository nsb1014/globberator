"""Check paired eye seats and a fitted tentacle fringe on a reimported moving bell."""

import sys
import tempfile
from pathlib import Path

import bpy
import numpy as np
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from globberator import baker, deformation, export, pose_probes
from globberator.cli import build, reset
from tests import rigs
from tests.blender.application_motion import attach


def tree(points, faces):
    return BVHTree.FromPolygons(points.tolist(), faces, all_triangles=True)


def check(directory, construction):
    reset()
    recipe = attach(attach(rigs.legless(), "bell_radial"), "tentacle_fringe")
    if construction == "solid":
        recipe["construction"] = "solid"
    result = build(recipe, "preview")
    baker.bake_all(result["armature"], clips=["rim_retract"])
    path = directory / f"bell-{construction}.glb"
    export.export(result, str(path), "glb")
    reset()
    scene = bpy.context.scene
    scene.render.fps = 30
    bpy.ops.import_scene.gltf(filepath=str(path))
    arm = next(obj for obj in scene.objects if obj.type == "ARMATURE")
    body, details = sorted(baker.skinned_meshes(arm), key=lambda obj: obj.name.endswith("_parts"))
    track, = arm.animation_data.nla_tracks
    arm.animation_data.action = None
    pose_probes.activate_track(arm, track)
    graph = bpy.context.evaluated_depsgraph_get()
    arm.data.pose_position = "REST"
    graph.update()
    rim_mesh, rest = deformation._geometry(body, graph)
    rim_mesh.calc_loop_triangles()
    faces = [tuple(t.vertices) for t in rim_mesh.loop_triangles]
    cup = tree(rest, faces)
    mesh, points = deformation._geometry(details, graph)
    mesh.calc_loop_triangles()
    triangles = np.asarray([tuple(t.vertices) for t in mesh.loop_triangles])
    eyes = []
    for group in ("P_eyes", "P_eyes_m"):
        ids = details.vertex_groups[group].index
        owned = np.array([any(g.group == ids for g in v.groups) for v in mesh.vertices])
        eyes.append(triangles[owned[triangles].all(axis=1)])
    # Choose proximal tentacle points in the moving quadrant using their actual
    # rest clearance. Unweighted distal strands remain free to trail the bell.
    fringe = {details.vertex_groups[n].index for n in ("P_tentacle_fringe", "bell_rim")
              if n in details.vertex_groups}
    roots = [v.index for v in mesh.vertices if any(g.group in fringe for g in v.groups)
             and points[v.index, 0] > .15 and cup.find_nearest(points[v.index])[3] < .01][::8]
    assert len(roots) > 50
    arm.data.pose_position = "POSE"
    max_travel = 0
    for frame in range(round(track.strips[0].frame_start), round(track.strips[-1].frame_end) + 1):
        scene.frame_set(frame)
        host = deformation._geometry(body, graph)[1]
        posed = deformation._geometry(details, graph)[1]
        cup = tree(host, faces)
        max_travel = max(max_travel, np.linalg.norm(host - rest, axis=1).max())
        clearance = [cup.find_nearest(posed[i])[3] for i in roots]
        assert np.quantile(clearance, .95) < .015, (construction, frame, max(clearance))
        left, right = [tree(posed, group) for group in eyes]
        assert left.overlap(cup) and right.overlap(cup), (construction, frame, "eye seat")
        assert not left.overlap(right), (construction, frame, "paired eye overlap")
    assert max_travel > .08, (construction, max_travel)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        for construction in ("skin", "solid"):
            check(Path(directory), construction)
