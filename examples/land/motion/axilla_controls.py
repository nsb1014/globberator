"""Locate non-neighboring triangular intersections during held forelimb controls."""
import argparse
import hashlib
import json
from math import radians
from pathlib import Path
import sys

import bpy
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree
import numpy as np


def world_points(obj):
    mesh = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
    coords = np.empty(len(mesh.data.vertices)*3, dtype=np.float32)
    mesh.data.vertices.foreach_get("co", coords)
    matrix = np.array(mesh.matrix_world)
    return coords.reshape(-1,3) @ matrix[:3,:3].T + matrix[:3,3]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("asset", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("clips", nargs="*")
    parser.add_argument("--side", choices=["near", "far"], default="near")
    parser.add_argument("--step", type=float, default=.25)
    args = parser.parse_args(sys.argv[sys.argv.index("--")+1:])
    if args.step <= 0:
        parser.error("--step must be positive")
    asset, report, clips = args.asset, args.report, args.clips
    fore = "fore" if args.side == "near" else "fore_m"
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.context.scene.render.fps = 30
    if asset.suffix == ".blend":
        bpy.ops.wm.open_mainfile(filepath=str(asset.resolve()))
    else:
        bpy.ops.import_scene.gltf(filepath=str(asset.resolve()))
    objects = list(bpy.context.scene.objects)
    arm, = (o for o in objects if o.type == "ARMATURE")
    skin, = (o for o in objects if o.type=="MESH" and "skin" in o.name.lower())
    if arm.animation_data:
        arm.animation_data.action=None
        for t in arm.animation_data.nla_tracks:
            t.mute=True
    for bone in arm.pose.bones:
        bone.matrix_basis=Matrix.Identity(4)
    bpy.context.view_layer.update()
    rest = world_points(skin)
    skin.data.calc_loop_triangles()
    faces = np.array([f.vertices[:] for f in skin.data.loop_triangles])
    centers = rest[faces].mean(axis=1)
    proximal = [arm.matrix_world @ arm.pose.bones[n].head for n in (f"{fore}_0", f"{fore}_1")]
    margin = np.array([.14,.14,.13])
    lo = np.min(proximal,axis=0) - margin
    hi = np.max(proximal,axis=0) + margin
    indices = np.flatnonzero(np.all((centers>=lo)&(centers<=hi),axis=1))
    verts, remap = np.unique(faces[indices],return_inverse=True)
    triangles = remap.reshape(-1,3)
    # glTF duplicates vertices along UV, normal and material seams. Join equal
    # rest positions for the adjacency test only, keeping raw positions for BVH.
    _, canonical = np.unique(np.round(rest[verts],6),axis=0,return_inverse=True)
    neighbors = [set(f) for f in canonical[triangles]]
    def hits(pos):
        tree=BVHTree.FromPolygons(pos[verts].tolist(),triangles.tolist(),all_triangles=True)
        return {(i,j) for i,j in tree.overlap(tree) if i<j and neighbors[i].isdisjoint(neighbors[j])}
    baseline=hits(rest)
    controls={}
    for joint, angle in ((f"{fore}_0",-22),(f"{fore}_0",22),(f"{fore}_1",50),(f"{fore}_1",-16)):
        b=arm.pose.bones[joint]
        axis=b.matrix.inverted().to_3x3() @ Vector((1,0,0))
        b.matrix_basis=Matrix.Rotation(radians(angle),4,axis.normalized())
        bpy.context.view_layer.update()
        posed=world_points(skin)
        new=sorted(hits(posed)-baseline)
        touched=sorted({int(indices[i]) for pair in new for i in pair})
        pts=rest[faces[touched]].reshape(-1,3) if touched else None
        controls[f"{joint} at {angle} degrees"]={
            "new_nonadjacent_pairs":len(new),"surface_triangles":len(touched),
            "rest_bounds_xyz":None if pts is None else [pts.min(axis=0).tolist(),pts.max(axis=0).tolist()],
            "triangle_pairs":[[int(indices[i]),int(indices[j])] for i,j in new]}
        b.matrix_basis=Matrix.Identity(4)
        bpy.context.view_layer.update()
    animated = {}
    if clips:
        scene = bpy.context.scene
        scene.render.fps = 30
        for bone in arm.pose.bones:
            bone.matrix_basis = Matrix.Identity(4)
        for name in clips:
            track = arm.animation_data.nla_tracks[name]
            for t in arm.animation_data.nla_tracks:
                t.mute = t != track
            strip = track.strips[0]
            frames = np.arange(strip.frame_start, strip.frame_end+.01,args.step)
            events = []
            for f in frames:
                scene.frame_set(int(f), subframe=float(f%1))
                new_pairs = hits(world_points(skin)) - baseline
                if new_pairs:
                    touched = sorted({int(indices[i]) for pair in new_pairs for i in pair})
                    points = rest[faces[touched]].reshape(-1,3)
                    events.append({"frame":float(f),"pairs":len(new_pairs),
                                   "rest_bounds_xyz":[points.min(axis=0).tolist(),points.max(axis=0).tolist()]})
            animated[name] = {"samples":len(frames), "events":events}
    report.write_text(json.dumps({"asset_sha256":hashlib.sha256(asset.read_bytes()).hexdigest(),
        "triangles_in_region":len(indices),"region_rest_bounds":[lo.tolist(),hi.tolist()],
        "overlaps_at_rest":len(baseline),"controls":controls,f"{args.side}_axilla_clips":animated,"sample_step":args.step,"side":args.side},indent=2)+"\n")
    print([(k,v["new_nonadjacent_pairs"]) for k,v in controls.items()])


if __name__=="__main__":
    main()
