"""Rebake the repaired joints and check edge lengths on the imported GLBs.

blender -b -t 2 --python-exit-code 1 -P tests/blender/baked_skinning.py
"""
import sys
import tempfile
from pathlib import Path

import bpy
import numpy as np
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from globberator import asset_audit, baker, deformation, export, pose_probes
from globberator.cli import build, reset
from tests import rigs
from tests.blender.ankle_surface import check_ankle_surfaces
from tests.blender.application_motion import attach
from tests.blender.wrist_surface import check_wrist_surfaces


def check_flight_connectors(rig):
    """Check continuous bat connectors and the bird shank inside its toe pad."""
    scene = bpy.context.scene
    arm = next(obj for obj in scene.objects if obj.type == "ARMATURE")
    shells = []
    for obj in (obj for obj in bpy.context.scene.objects if obj.type == "MESH"):
        mesh = obj.data
        edges = np.empty((len(mesh.edges), 2), dtype=np.int32)
        mesh.edges.foreach_get("vertices", edges.ravel())
        for _, _, indices, faces in deformation._shells(obj, mesh, edges, 0):
            owners = {obj.vertex_groups[g.group].name for i in indices for g in mesh.vertices[int(i)].groups
                      if g.weight > .65}
            shells.append((owners, obj, indices, faces))
    for limb in rig["limbs"]:
        if limb["tip"] == "foot_avian":
            shin, foot = [rig["names"][i] for i in limb["bones"][-2:]]
            _, obj, shaft, _ = next(shell for shell in shells if shin in shell[0])
            _, pad_obj, pad, faces = next(shell for shell in shells if shell[0] == {foot})
            ankle = arm.matrix_world @ arm.data.bones[foot].head_local
            axis = (ankle - arm.matrix_world @ arm.data.bones[shin].head_local).normalized()
            depths = [(obj.matrix_world @ obj.data.vertices[int(i)].co - ankle).dot(axis) for i in shaft]
            cap = shaft[np.asarray(depths) >= max(depths) - .60 * limb["radii"][-1]]
            assert len(cap) >= 3, (foot, len(cap))
            track = arm.animation_data.nla_tracks["walk"]
            pose_probes.activate_track(arm, track)
            for frame in np.linspace(track.strips[0].frame_start, track.strips[-1].frame_end, 9):
                scene.frame_set(int(frame), subframe=frame % 1)
                dg = bpy.context.evaluated_depsgraph_get()
                _, points = deformation._geometry(obj, dg)
                pad_points = points if obj == pad_obj else deformation._geometry(pad_obj, dg)[1]
                tree = BVHTree.FromPolygons(pad_points[pad], faces, all_triangles=True)
                for i in cap:
                    near, normal, _, _ = tree.find_nearest(points[i])
                    # The entire rim needs clearance inside the plantar pad throughout toe-off.
                    depth = -normal.dot(points[i] - np.asarray(near))
                    assert depth > .10 * limb["radii"][-1], (foot, frame, i, depth)
            continue
        if limb["tip"] == "bat_hindfoot":
            required = limb["bones"][-2:]
        elif limb.get("finger_guides"):
            required = [limb["bones"][0], *limb["finger_guides"][::2]]
        else:
            continue
        names = {rig["names"][i] for i in required}
        assert any(names <= owners for owners, *_ in shells), (limb["name"], names)


def run(directory):
    hand = attach(rigs.humanoid(), "mouth_jaws", u=.97, theta=-90)
    insect = attach(rigs.legged(3), "wing_bat", u=.65, theta=60)
    glider = attach(dict(rigs.quadruped(), locomotion="flight"), "multianchor_glide_membrane")
    for name, recipe, clip, lower, upper in (
        ("horse", rigs.quadruped(), "run", .50, 2.),
        ("hand", hand, "grasp", .35, 2.),
        ("insect", insect, "run", .99, 1.01),
        ("glider", glider, "scan", .35, 2.),
        ("bat", rigs.metaball_flyer(), "glide", .35, 2.),
        ("bird", dict(rigs.winged_biped(), locomotion="flight"), "walk", .35, 2.),
        ("bell", attach(rigs.legless(), "bell_radial"), "rim_retract", .35, 2.),
    ):
        reset()
        result = build(recipe, "preview")
        baker.bake_all(result["armature"], clips=[clip, "run"] if name == "hand" else [clip])
        path = directory / f"{name}.glb"
        export.export(result, str(path), "glb")
        step = .5 if name == "insect" else None
        measurement = asset_audit.read_artifact(path, selected=[clip], step=step)["clips"][clip]
        if name in ("bat", "bird"):
            check_flight_connectors(result["rig"])
        if name == "hand":
            arm, = (obj for obj in bpy.context.scene.objects if obj.type == "ARMATURE")
            check_wrist_surfaces(arm, result["rig"])
            check_ankle_surfaces(arm, result["rig"])
        if name in ("insect", "glider"):
            assert not measurement["new_shell_contacts"], (name, clip, measurement["new_shell_contacts"])
        assert measurement["playback"] == "moving", (name, clip)
        ratios = measurement["min_edge_ratio"], measurement["max_edge_ratio"]
        assert lower <= ratios[0] <= ratios[1] <= upper, (name, clip, ratios)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        run(Path(directory))
