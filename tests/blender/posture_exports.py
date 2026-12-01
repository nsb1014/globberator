"""Compare sampled baked mesh poses before and after a GLB round trip.

Run from the checkout with blender -b -t 2 --python-exit-code 1 -P tests/blender/posture_exports.py.
"""
import json
from pathlib import Path
import sys
import tempfile

import bpy
import numpy as np
from scipy.spatial import cKDTree

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from globberator import baker, export
from globberator.cli import build, objs, reset
from tests import phase_f_walk, rigs
from tests.blender.blender_locomotion import specimen


def sampled_surfaces(arm, meshes, clip):
    # The importer activates the first action as well as creating NLA tracks.
    arm.animation_data.action = None
    tracks = arm.animation_data.nla_tracks
    for track in tracks:
        track.mute = track.name != clip
    strip = tracks[clip].strips[0]
    start, end = round(strip.frame_start), round(strip.frame_end)
    frames = sorted({start, end, start + 1, end - 1,
                     *(round(start + (end - start) * i / 12) for i in range(1, 12))})
    samples = {}
    for frame in frames:
        bpy.context.scene.frame_set(frame)
        surfaces = {}
        for mesh in meshes:
            posed = mesh.evaluated_get(bpy.context.evaluated_depsgraph_get())
            points = np.empty((len(posed.data.vertices), 3), dtype=np.float32)
            posed.data.vertices.foreach_get("co", points.ravel())
            transform = np.asarray(posed.matrix_world)
            surfaces[mesh.name] = points @ transform[:3, :3].T + transform[:3, 3]
        samples[frame - start] = surfaces
    tracks[clip].mute = True
    return samples


def check(result, clips, baked=False):
    arm = result["armature"]
    if not baked:
        baker.bake_all(arm, clips)
    fps = bpy.context.scene.render.fps
    expected = {clip: sampled_surfaces(arm, objs(result), clip) for clip in clips}
    with tempfile.TemporaryDirectory() as folder:
        path = export.export(result, str(Path(folder) / "review.glb"))
        reset()
        bpy.context.scene.render.fps = fps
        assert bpy.ops.import_scene.gltf(filepath=path) == {"FINISHED"}
    arm = next(obj for obj in bpy.context.scene.objects if obj.type == "ARMATURE")
    meshes = baker.skinned_meshes(arm)
    for clip, reference in expected.items():
        actual = sampled_surfaces(arm, meshes, clip)
        assert actual.keys() == reference.keys(), (clip, "frame count")
        peak = 0.
        for frame, originals in reference.items():
            assert actual[frame].keys() == originals.keys(), (clip, "skinned meshes")
            for name, points in originals.items():
                imported = actual[frame][name]
                # glTF duplicates seam vertices. Compare both directions so missing
                # or extra geometry cannot be hidden by a many-to-one match.
                peak = max(peak, cKDTree(points).query(imported)[0].max(),
                           cKDTree(imported).query(points)[0].max())
        print("posture GLB", json.dumps(dict(clip=clip, frames=len(reference), maximum_m=peak)), flush=True)
        assert peak < .00005, (clip, peak)


def run():
    for case in phase_f_walk.CASES:
        reset()
        check(build(phase_f_walk.recipe(case), "preview"), ["walk"])
    for source, clips in [(rigs.hopper(), ["hop", "walk"]), (rigs.pawed_quadruped(), ["walk"]),
                          (rigs.legged(4), ["walk"])]:
        reset()
        check(build(source, "preview"), clips)
    reset()
    check(specimen("flight", wings=True, fins=True, metaball=True),
          ["fly", "fly_to_glide", "glide", "glide_to_fly"])


if __name__ == "__main__":
    run()
