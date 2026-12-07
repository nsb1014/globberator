"""Bake procedural motion into Blender actions (one NLA track per clip) so every
exporter (glTF, FBX, USD) carries all clips."""
import json
import math

import bpy

from mathutils import Matrix, Quaternion, Vector

from .animator import (
    ACTIONS, BACKV, FREE_CLIPS, FREE_LOOPS, GROUND_CLIPS, IDLE_LOOP, LEGACY_CLIPS, TURNS,
    C4i, Animator, available_clips, write_pose,
)
from . import builder, catalog, file_format, leg_pose

FPS = 30
CLIPS = list(LEGACY_CLIPS)
SMOOTH_LOOPS = (*FREE_LOOPS, "crawl")


def rig_of(arm):
    return json.loads(arm[file_format.ARMATURE_RIG])


def fitted_rig_of(arm):
    rig = rig_of(arm)
    # Earlier baked assets already store their fitted tip socket and controls.
    # Recover their walking footprint and toe-pad roll from that same surface.
    surfaces = {}
    for limb in rig["limbs"]:
        recover_pad = limb.get("stance") == "digitigrade" and "pad_roll_surface" not in limb
        recover_walk = "walk_sole_z" not in limb and "length" in limb
        if not (recover_pad or recover_walk):
            continue
        if (limb.get("socket") or {}).get("kind") != "foot" or "tip_scale" not in limb:
            continue
        part = catalog.get(limb.get("tip"))
        if part:
            params = {**part.defaults(), **limb.get("tip_params", {})}
            key = part.id, tuple(sorted(params.items()))
            if key not in surfaces:
                surfaces[key] = builder.part_points(part, params, seated=True)
            frame = Matrix(limb["socket"]["frame"])
            if recover_pad:
                limb["pad_roll_surface"] = builder.pad_roll_surface(surfaces[key], frame, limb["tip_scale"])
            if recover_walk:
                limb["walk_sole_z"] = builder.walking_sole_z(surfaces[key], frame, limb["tip_scale"], limb["length"])
    return rig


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


def skin_owners(meshes, names):
    """For every vertex of the meshes in order, the index of the bone that carries it most."""
    index = {name: i for i, name in enumerate(names)}
    owners = []
    for ob in meshes:
        groups = {g.index: g.name for g in ob.vertex_groups}
        for v in ob.data.vertices:
            best = max(v.groups, key=lambda g: g.weight, default=None)
            owners.append(index.get(groups.get(best.group)) if best and best.weight > 0 else None)
    return owners


def skin_points(meshes):
    """Deformed vertex positions of the meshes in the recipe frame, in skin_owners order."""
    depsgraph = bpy.context.evaluated_depsgraph_get()
    points = []
    for ob in meshes:
        evaluated = ob.evaluated_get(depsgraph)
        mesh = evaluated.to_mesh()
        points += [C4i @ (ob.matrix_world @ v.co) for v in mesh.vertices]
        evaluated.to_mesh_clear()
    return points


def _record(arm, rig, clip, contacts=None, tracker=None):
    an = Animator(rig)
    if not an.can_play(clip):
        raise ValueError(f"Clip {clip!r} is unavailable. Available clips: {', '.join(an.clips)}")
    variant = (an.ground_variant(clip) or {}).get("base") is not None   # directional or curving loop
    loop, frames, dt = True, 0, 1.0 / FPS
    if clip == "idle":
        an.play("idle")
        an.advance_to(IDLE_LOOP)
        length = IDLE_LOOP
    elif clip in GROUND_CLIPS or variant:
        an.play(clip)
        cyc = an.cycle_length() if an.legs or clip == "crawl" else 1.0 / max(an._slither_rate(), 0.05)
        frames = max(8, round(cyc * FPS))
        dt = cyc / frames
        for _ in range(frames * 3):
            an.step(dt)
        length = cyc
    elif clip in FREE_CLIPS:
        an.play(clip)
        length = an.cycle_length()
        loop = clip in FREE_LOOPS
    elif clip == "walk_halt":
        an.play("walk")
        an.advance_to(2 * an.cycle_length())
        an.play(clip)
        length, loop = ACTIONS[clip]["length"], False
    else:
        an.play("idle")
        an.advance_to(IDLE_LOOP)
        an.play(clip)
        length = ACTIONS[clip]["length"]
        loop = False
    if frames == 0:
        frames = round(length * FPS)
        dt = length / frames
    poses = []
    roots = [] if clip in (*FREE_CLIPS, *GROUND_CLIPS) or variant or clip == "walk_halt" else None
    initial = an.world.inv()
    for f in range(frames + 1):
        if contacts is not None and clip == "walk" and f < frames:
            standing = [leg for leg in an.legs if not leg["swinging"]]
            frame = {"time": f / FPS, "travel": list(an.world.o),
                     "stance": [rig["names"][leg["bones"][-1]] for leg in standing]}
            contacts.append(frame)
        if roots is not None:
            transform = initial @ an.world
            forward = transform.b @ BACKV
            heading = math.degrees(math.atan2(forward.x, forward.z))
            roots.append([*(round(float(v), 7) for v in transform.o), round(heading, 6)])
        if tracker is not None:
            tracker.add(an)
        write_pose(arm, an)
        pose = {pb.name: (pb.location.copy(), pb.rotation_quaternion.copy(), pb.scale.copy()) for pb in arm.pose.bones}
        if poses and roots is not None:
            for name, (_, rotation, _) in pose.items():
                if rotation.dot(poses[-1][name][1]) < 0.0:
                    rotation.negate()
        poses.append(pose)
        if f < frames:
            an.step(dt)
    if loop:
        poses[-1] = poses[0]
    return poses, length, loop, roots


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


def bake(arm, clip, contacts=None, tracker=None):
    rig = fitted_rig_of(arm)
    poses, length, loop, roots = _record(arm, rig, clip, contacts, tracker)
    act = _keyframe(arm, clip, poses)
    slot = getattr(arm.animation_data, "action_slot", None)
    if clip in FREE_CLIPS or clip == "crawl":
        _smooth_curves(act, slot, loop)
    elif roots is not None or (clip == "hop" and sum(limb["role"] == "leg" for limb in rig["limbs"]) == 1):
        # glTF samples gait poses at the bake rate and interpolates between keys.
        # Blender's default Bezier handles otherwise shift the skin between those samples.
        for curve in _action_curves(act, slot):
            for key in curve.keyframe_points:
                key.interpolation = "LINEAR"
    act[file_format.ACTION_LOOP] = loop
    act[file_format.ACTION_LENGTH] = length
    if roots is not None:
        act[file_format.ACTION_ROOT_TRAVEL] = json.dumps({
            "fps": FPS, "columns": ["x", "y", "z", "yaw_degrees"], "samples": roots,
        })
    return act


def bake_all(arm, clips=None, contacts=None, travel=None):
    available = available_clips(rig_of(arm))
    clips = available if clips is None else tuple(clips)
    for clip in clips:
        if clip not in available:
            raise ValueError(f"Clip {clip!r} is unavailable. Available clips: {', '.join(available)}")
    bpy.context.scene.render.fps = FPS
    ad = arm.animation_data_create()
    # Rebaking replaces the previous clips: drop their (fake-user protected) actions too.
    stale = {st.action for t in ad.nla_tracks for st in t.strips if st.action is not None}
    if ad.action is not None:
        stale.add(ad.action)
    ad.action = None
    for t in list(ad.nla_tracks):
        ad.nla_tracks.remove(t)
    for act in stale:
        act.use_fake_user = False
        if act.users == 0:
            bpy.data.actions.remove(act)
    out = {}
    for clip in clips:
        act = bake(arm, clip, contacts)
        track = ad.nla_tracks.new()
        track.name = clip
        strip = track.strips.new(clip, 1, act)
        strip.name = clip
        track.mute = True
        out[clip] = act[file_format.ACTION_LENGTH]
        if travel is not None and file_format.ACTION_ROOT_TRAVEL in act:
            travel[clip] = json.loads(act[file_format.ACTION_ROOT_TRAVEL])
    ad.action = None
    for pb in arm.pose.bones:
        pb.matrix_basis.identity()
    return out


def _snapshot(arm):
    return {pb.name: (pb.location.copy(), pb.rotation_quaternion.copy(), pb.scale.copy()) for pb in arm.pose.bones}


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


# ------------------------------------------------------------------ custom clips
# Public helpers for build-local motion. They store a clip the
# way bake_all does, so checks, export and library tools treat it like a native clip.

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


def bake_variants(arm, names):
    """Bake directional (walk_left, run_back_right ...) and curving (walk_turn_left ...)
    loops as extra in-place clips. Returns each clip's length and root travel."""
    out = {}
    for name in names:
        tracker = leg_pose.Tracker()
        act = bake(arm, name, tracker=tracker)
        _add_track(arm, name, act)
        out[name] = {"seconds": act[file_format.ACTION_LENGTH],
                     "root_travel": json.loads(act[file_format.ACTION_ROOT_TRAVEL]),
                     "leg_pose": tracker.report()}
    return out


def _bake_root_motion(arm, rig, an, name, *, seconds=None, max_seconds=12.0, hold=.25):
    """Record a one-shot clip that carries root motion, with contact measurements.

    Runs for `seconds`, or until the animator reports the motion done (then holds
    briefly), capped at `max_seconds`.
    """
    dt = 1.0 / FPS
    limit = round((seconds if seconds is not None else max_seconds) * FPS)
    poses, drift, sink, lift, stance = [], 0.0, 0.0, {}, 0
    tracker = leg_pose.Tracker()
    done_at = None
    f = 0
    while True:
        for leg in an.legs:
            sole = an.posed_sole(leg)
            ground_y = an._ground(sole).y
            if leg["swinging"]:
                key = rig["names"][leg["bones"][-1]]
                lift[key] = max(lift.get(key, 0.0), sole.y - ground_y)
            else:
                stance += 1
                drift = max(drift, (sole - leg["plant"]).length / max(leg["length"], .01))
                sink = max(sink, (ground_y - sole.y) / max(leg["length"], .01))
        tracker.add(an)
        write_pose(arm, an, root_motion=True)
        poses.append(_snapshot(arm))
        if seconds is None and done_at is None and an.motion_done():
            done_at = f
        if f >= limit or (done_at is not None and f - done_at >= round(hold * FPS)):
            break
        an.step(dt)
        f += 1
    act = _keyframe(arm, name, poses)
    act[file_format.ACTION_LOOP] = False
    act[file_format.ACTION_LENGTH] = f / FPS
    _add_track(arm, name, act)
    facing = an.world.b @ BACKV
    return {"clip": name, "seconds": f / FPS, "travel": [round(float(v), 4) for v in an.world.o],
            "heading_degrees": round(math.degrees(math.atan2(facing.x, facing.z)), 3),
            "finished": seconds is not None or done_at is not None,
            "stance_samples": stance, "max_stance_drift_leg_lengths": round(drift, 5),
            "max_sink_leg_lengths": round(sink, 5),
            "min_swing_lift": round(min(lift.values()), 5) if lift else None,
            "leg_pose": tracker.report()}


def bake_terrain(arm, clip, ground, seconds=4.0, name=None):
    """Bake a one-shot `clip` (walk, run or crawl) walking straight ahead over `ground`.

    The clip carries root motion, so the creature climbs and descends with the
    terrain in any engine. Returns the clip name, length and contact measurements.
    """
    rig = fitted_rig_of(arm)
    an = Animator(rig, ground=ground)
    if clip not in GROUND_CLIPS or clip not in an.clips:
        raise ValueError(f"Terrain clips are walk, run or crawl on this rig; available: {', '.join(an.clips)}")
    an.play(clip)
    return _bake_root_motion(arm, rig, an, name or f"{clip}_terrain", seconds=seconds)


def bake_turn(arm, name):
    """Bake a turn in place (turn_left_90, turn_right_180 ...) with its rotation as root motion."""
    rig = fitted_rig_of(arm)
    an = Animator(rig)
    if name not in TURNS or not an.can_play(name):
        raise ValueError(f"{name!r} needs legs and one of: {', '.join(TURNS)}")
    an.play(name)
    report = _bake_root_motion(arm, rig, an, name)
    report["heading_error_degrees"] = round(report["heading_degrees"] - TURNS[name], 3)
    return report


def bake_path(arm, points, base="walk", ground=None, name=None):
    """Bake a one-shot walk (or run) that steers along recipe-space points (x, z), optionally over `ground`."""
    rig = fitted_rig_of(arm)
    an = Animator(rig, ground=ground)
    an.follow_path(points, base)
    length = sum(((Vector((x1, 0, z1)) - Vector((x0, 0, z0))).length
                  for (x0, z0), (x1, z1) in zip([(0.0, 0.0), *points], points)))
    budget = 6.0 + 3.0 * length / max(an.path_speed, .05)
    report = _bake_root_motion(arm, rig, an, name or f"{base}_path", max_seconds=budget)
    end = Vector((an.world.o.x, 0.0, an.world.o.z))
    report["end_distance"] = round((end - an.path[-1]).length, 4)
    report["path_length"] = round(length, 4)
    return report


def bake_reach(arm, target, limb=None, name="reach_target"):
    """Bake a one-shot reach toward `target` (recipe space, creature at the origin facing +Z).

    Returns the arm used, the closest distance its tip came to the target and
    whether the target is within the arm's length from the shoulder.
    """
    rig = fitted_rig_of(arm)
    an = Animator(rig)
    an.play("idle")
    an.advance_to(IDLE_LOOP)
    an.set_reach_target(target, limb)
    an.play("reach")
    length = ACTIONS["reach"]["length"]
    frames = round(length * FPS)
    arm_state, goal = an.reach_arm, an.reach_target
    poses, closest = [], float("inf")
    for f in range(frames + 1):
        closest = min(closest, (an.posed_tip(arm_state) - goal).length)
        write_pose(arm, an)
        poses.append(_snapshot(arm))
        if f < frames:
            an.step(length / frames)
    act = _keyframe(arm, name, poses)
    act[file_format.ACTION_LOOP] = False
    act[file_format.ACTION_LENGTH] = length
    _add_track(arm, name, act)
    shoulder = an.world @ arm_state["rest_j"][0]
    span = sum(arm_state["lengths"])
    return {"clip": name, "seconds": length, "limb": arm_state["l"]["uid"], "side": arm_state["side"],
            "closest_distance": round(closest, 5), "arm_length": round(span, 5),
            "within_reach": (goal - shoulder).length <= span}
