"""Read and store clips on a Blender armature: one muted NLA track per clip, so
every exporter carries them all."""
import json

import bpy
from mathutils import Quaternion, Vector

from . import file_format

FPS = 30


def rig_of(arm):
    return json.loads(arm[file_format.ARMATURE_RIG])


def skinned_meshes(arm):
    """Mesh objects actively deformed by the armature."""
    return [o for o in bpy.data.objects if o.type == "MESH" and any(
        m.type == "ARMATURE" and m.object == arm and m.show_viewport
        and (m.use_vertex_groups or m.use_bone_envelopes)
        for m in o.modifiers)]


def unbound_meshes(arm):
    """Meshes this armature owns, weighted to its deform bones, that no active modifier deforms.

    A mesh is owned when it is an object child of the armature or carries an armature
    modifier targeting it. Meshes parented to a single bone move rigidly and are excluded.
    """
    deform = {bone.name for bone in arm.data.bones if bone.use_deform}
    bound = {o.name for o in skinned_meshes(arm)}
    return [o for o in bpy.data.objects if o.type == "MESH" and o.name not in bound
            and ((o.parent == arm and o.parent_type != "BONE")
                 or any(m.type == "ARMATURE" and m.object == arm for m in o.modifiers))
            and any(g.name in deform for g in o.vertex_groups)]


def _action_curves(action, slot):
    if slot is not None and action.layers:
        return action.layers[0].strips[0].channelbag(slot).fcurves
    return action.fcurves


def _smooth_curves(action, slot, loop, curves=None):
    for curve in curves if curves is not None else _action_curves(action, slot):
        keys = curve.keyframe_points
        if len(keys) < 3:
            continue
        if loop:
            curve.modifiers.new("CYCLES")
        for i, key in enumerate(keys):
            frame, value = key.co
            # Loops duplicate the first key at the endpoint. Give both copies
            # the same centered tangent. Transitions retain endpoint velocity.
            if not loop and i == 0:
                tangent = (-3 * value + 4 * keys[1].co.y - keys[2].co.y) * .5
            elif not loop and i == len(keys) - 1:
                tangent = (3 * value - 4 * keys[i - 1].co.y + keys[i - 2].co.y) * .5
            else:
                previous = keys[i - 1 if i else len(keys) - 2]
                following = keys[i + 1 if i < len(keys) - 1 else 1]
                tangent = (following.co.y - previous.co.y) * .5
            key.interpolation = "BEZIER"
            key.handle_left_type = key.handle_right_type = "FREE"
            key.handle_left = (frame - 1 / 3, value - tangent / 3)
            key.handle_right = (frame + 1 / 3, value + tangent / 3)
        curve.update()


def _keyframe(arm, clip, poses):
    """Write recorded poses into a new action on the armature."""
    act = bpy.data.actions.new("%s_%s" % (arm.name.replace("_rig", ""), clip))
    act.use_fake_user = True
    arm.animation_data_create()
    arm.animation_data.action = act
    unit_scale = Vector((1, 1, 1))
    animated_scale = {name for pose in poses for name, (_, _, scale) in pose.items()
                      if (scale - unit_scale).length > 1e-4}
    for f, pose in enumerate(poses):
        for pb in arm.pose.bones:
            loc, q, s = pose[pb.name]
            pb.location, pb.scale = loc, s
            mode = pb.rotation_mode
            if mode == "AXIS_ANGLE":
                axis, angle = q.to_axis_angle()
                pb.rotation_axis_angle = (angle, *axis)
                rotation_path = "rotation_axis_angle"
            elif mode == "QUATERNION":
                pb.rotation_quaternion = q
                rotation_path = "rotation_quaternion"
            else:
                pb.rotation_euler = q.to_euler(mode, pb.rotation_euler)
                rotation_path = "rotation_euler"
            pb.keyframe_insert("location", frame=f + 1, group=pb.name)
            pb.keyframe_insert(rotation_path, frame=f + 1, group=pb.name)
            if f == 0 or pb.name in animated_scale:
                pb.keyframe_insert("scale", frame=f + 1, group=pb.name)
    return act


def _add_track(arm, name, act):
    """Add a baked action as its own muted NLA track, alongside the regular clips."""
    ad = arm.animation_data_create()
    track = ad.nla_tracks.new()
    track.name = name
    strip = track.strips.new(name, 1, act)
    strip.name = name
    track.mute = True
    ad.action = None
    for pb in arm.pose.bones:
        pb.matrix_basis.identity()


def snapshot(arm):
    """The armature's current pose, for save_clip(poses=...)."""
    result = {}
    for pb in arm.pose.bones:
        if pb.rotation_mode == "QUATERNION":
            rotation = pb.rotation_quaternion.copy()
        elif pb.rotation_mode == "AXIS_ANGLE":
            angle, *axis = pb.rotation_axis_angle
            rotation = Quaternion(axis, angle)
        else:
            rotation = pb.rotation_euler.to_quaternion()
        result[pb.name] = (pb.location.copy(), rotation, pb.scale.copy())
    return result


def action_curves(action, arm=None):
    """F-curves of an action in both the Blender 4 and Blender 5 (slotted) layouts."""
    slot = None
    if arm is not None and arm.animation_data is not None and arm.animation_data.action == action:
        slot = getattr(arm.animation_data, "action_slot", None)
    if slot is None and getattr(action, "slots", None):
        slot = action.slots[0]
    return _action_curves(action, slot)


def save_clip(arm, name, poses=None, *, action=None, loop, seconds=None, root_travel=None,
              interpolation="LINEAR"):
    """Store a custom clip on its own muted NLA track named ``name`` and return its length.

    Give either ``poses`` (one ``snapshot(arm)`` per frame at ``FPS``, starting at frame 1)
    or an ``action`` already keyed on this armature. ``seconds`` defaults to the keyed span.
    ``root_travel`` is a list of ``[x, y, z, yaw_degrees]`` samples at ``FPS`` for a clip
    baked in place. ``interpolation`` is ``"LINEAR"`` (matches glTF sampling), ``"SMOOTH"``
    (centered tangents; a loop also gets a cycle modifier) or ``"KEEP"``. An existing track
    with the same name is replaced.
    """
    if (poses is None) == (action is None):
        raise ValueError("save_clip needs exactly one of poses or action")
    if interpolation not in ("LINEAR", "SMOOTH", "KEEP"):
        raise ValueError("interpolation must be LINEAR, SMOOTH or KEEP")
    if poses is not None:
        if len(poses) < 2:
            raise ValueError("save_clip needs at least two poses")
        action = _keyframe(arm, name, poses)
    ad = arm.animation_data_create()
    ad.action = action  # binds the action slot on Blender 5
    curves = action_curves(action, arm)
    if interpolation == "LINEAR":
        for curve in curves:
            for key in curve.keyframe_points:
                key.interpolation = "LINEAR"
    elif interpolation == "SMOOTH":
        _smooth_curves(action, None, loop, curves)   # curves already resolved the Blender 5 slot
    first, last = action.frame_range
    length = float(seconds) if seconds is not None else (last - first) / FPS
    if length <= 0:
        raise ValueError("A clip needs a positive length")
    action[file_format.ACTION_LOOP] = bool(loop)
    action[file_format.ACTION_LENGTH] = length
    if root_travel is not None:
        action[file_format.ACTION_ROOT_TRAVEL] = json.dumps({
            "fps": FPS, "columns": ["x", "y", "z", "yaw_degrees"], "samples": [list(s) for s in root_travel]})
    action.use_fake_user = True
    old = ad.nla_tracks.get(name)
    if old is not None:
        replaced = {strip.action for strip in old.strips if strip.action is not None} - {action}
        ad.nla_tracks.remove(old)
        for stale in replaced:   # drop the replaced clip's action unless something else uses it
            if stale.users <= int(stale.use_fake_user):
                bpy.data.actions.remove(stale)
    _add_track(arm, name, action)
    return length
