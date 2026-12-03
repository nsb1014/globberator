"""blender -b --python-exit-code 1 -P tests/blender/export_contact.py -- path/to/bull.glb"""
import json
import sys
from pathlib import Path

import bpy

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from globberator.baker import skinned_meshes
from globberator.pose_probes import activate_track, binding_problem, stance_contacts


def measure(path):
    manifest = json.loads(path.with_suffix(".report.json").read_text())["contact"]
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=str(path))
    arm = next(o for o in bpy.context.scene.objects if o.type == "ARMATURE")
    track = arm.animation_data.nla_tracks.get("walk")
    assert track is not None, "Export has no walk track"
    start = track.strips[0].frame_start
    arm.animation_data.action = None
    arm.animation_data.use_nla = True
    for other in arm.animation_data.nla_tracks:
        other.mute = other != track
    problem = binding_problem(arm, track)
    assert not problem, problem
    activate_track(arm, track)
    return stance_contacts(skinned_meshes(arm), start, manifest)


def check(path):
    result = measure(path)
    assert result["status"] == "measured", result
    lift = result["swing_clearance"]
    print(path.stem, "stance height / drift", result["stance_height"], result["stance_drift"], "swing clearance", lift)
    assert lift and result["stance_height"] < .05 and result["stance_drift"] < .05 and min(lift.values()) > .025


if __name__ == "__main__":
    for filename in sys.argv[sys.argv.index("--") + 1:]:
        check(Path(filename))
