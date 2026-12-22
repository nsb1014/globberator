"""A clip preview shows no pose left over from another clip. Needs bpy.

Run python3 tests/clip_switch.py.
"""
from pathlib import Path
import sys

import bpy
import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from globberator import toolkit

# The bones each clip moves, and how far.
CLIPS = {"nod": {"head": 0.2}, "wave": {"head": 0.4, "arm": 1.0}, "still": {}}


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    data = bpy.data.armatures.new("rig")
    arm = bpy.data.objects.new("rig", data)
    bpy.context.scene.collection.objects.link(arm)
    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode="EDIT")
    for i, name in enumerate(("body", "head", "arm")):
        bone = data.edit_bones.new(name)
        bone.head, bone.tail = (i, 0, 0), (i, 0, 1)
    bpy.ops.object.mode_set(mode="OBJECT")
    animation = arm.animation_data_create()
    for name, moves in CLIPS.items():
        action = bpy.data.actions.new(name)
        animation.action = action
        for bone, x in {"body": 0.0, **moves}.items():
            arm.pose.bones[bone].location = (x, 0, 0)
            for frame in (1, 11):
                arm.pose.bones[bone].keyframe_insert("location", frame=frame)
        slot, animation.action = animation.action_slot, None
        track = animation.nla_tracks.new()
        track.name = name
        track.strips.new(name, 1, action).action_slot = slot
    for name in ("wave", "nod", "wave", "still", "nod"):
        toolkit._pose_clip(arm, name, 0.1)
        shown = arm.evaluated_get(bpy.context.evaluated_depsgraph_get())
        for bone in ("head", "arm"):
            np.testing.assert_allclose(shown.pose.bones[bone].matrix_basis.translation[0], CLIPS[name].get(bone, 0),
                                       atol=1e-6, err_msg=f"{bone} in {name}")


if __name__ == "__main__":
    main()
