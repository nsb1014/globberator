"""A clip preview shows that clip and nothing else. Needs bpy.

Run python3 tests/clip_switch.py, or blender -b -P tests/clip_switch.py --.
Add a saved handoff scene after -- to check that one.
"""
from pathlib import Path
import sys

import bpy
import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from globberator import toolkit

# The bones each clip moves, and how far.
CLIPS = {"nod": {"head": 0.2}, "wave": {"head": 0.4, "arm": 1.0}, "still": {}}
SECONDS = 0.1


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
    for name in ("wave", "nod", None, "wave", "still", "nod", None):
        shown = show(arm, name)
        for bone in ("head", "arm"):
            np.testing.assert_allclose(shown[bone].translation[0], arm.data.bones[bone].matrix_local.translation[0] + CLIPS.get(name, {}).get(bone, 0),
                                       atol=1e-6, err_msg=f"{bone} in {name}")


def reopened(path):
    """A saved scene keeps playing the first track it evaluated unless told.

    Compare each preview with its action played alone in a scene of its own.
    """
    names = [track.name for track in load(path).animation_data.nla_tracks]
    assert len(names) > 1, "one clip cannot show a wrong switch"
    alone = {None: {bone.name: bone.matrix_local.copy() for bone in load(path).data.bones}}
    for name in names:
        arm = load(path)
        strip = arm.animation_data.nla_tracks[name].strips[0]
        toolkit.clear_pose(arm)
        arm.animation_data.action, arm.animation_data.action_slot = strip.action, strip.action_slot
        frame = strip.action_frame_start + SECONDS * bpy.context.scene.render.fps
        bpy.context.scene.frame_set(int(frame), subframe=frame % 1)
        alone[name] = pose(arm)
    arm = load(path)
    for name in (*names, None, *reversed(names), None):
        shown = show(arm, name)
        for bone, matrix in alone[name].items():
            np.testing.assert_allclose(shown[bone], matrix, atol=1e-5, err_msg=f"{bone} in {name}")
    print(f"{len(names)} clips switch correctly in {Path(path).name}")


def load(path):
    bpy.ops.wm.open_mainfile(filepath=str(path))
    return next(o for o in bpy.context.scene.objects if o.type == "ARMATURE")


def pose(arm):
    shown = arm.evaluated_get(bpy.context.evaluated_depsgraph_get())
    return {bone.name: bone.matrix.copy() for bone in shown.pose.bones}


def show(arm, name):
    if name:
        toolkit._pose_clip(arm, name, SECONDS)
    else:
        toolkit._rest(arm)
        bpy.context.view_layer.update()
    return pose(arm)


if __name__ == "__main__":
    args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else sys.argv[1:]
    reopened(args[0]) if args else main()
