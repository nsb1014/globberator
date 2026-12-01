"""Pose-space skinning for a bat's continuous membrane and embedded finger spars."""
import math

import bpy
import numpy as np
from mathutils import Matrix, Vector

from . import kit


def surface_weights(vertices, stations, span, bones):
    """Share each membrane station and its spar between the same pair of guides."""
    along = [span.dot(j - stations[0]) for j in stations]
    coords = [span.dot(v - stations[0]) for v in vertices]
    parameters = np.interp(coords, along, np.arange(len(stations)))
    rows = []
    for p in parameters:
        i = min(int(p), len(bones) - 2)
        rows.append(tuple((b, w) for b, w in ((bones[i], 1 - (p - i)), (bones[i + 1], p - i)) if w > 0))
    return rows


def _frames(points, chord):
    spans = [(b - a).normalized() for a, b in zip(points, points[1:])]
    tangents = [spans[0], *(a + b for a, b in zip(spans, spans[1:])), spans[-1]]
    frames = []
    for tangent in tangents:
        normal = chord.cross(tangent).normalized()
        frames.append(Matrix((normal.cross(chord), normal, chord)).transposed())
    return frames


def _fold_action(arm, limb, names, guides, chord, dorsal):
    points = [kit.to_blender(p) for p in limb["joints"]]
    rests = [arm.data.bones[names[i]].matrix_local.copy() for i in guides]
    spans = [b - a for a, b in zip(points, points[1:])]
    hinges = [a.cross(b).normalized() for a, b in zip(spans, spans[1:])]
    ranges = [(math.radians(low) - a.angle(b), math.radians(high) - a.angle(b))
              for (low, high), a, b in zip(limb["joint_limits"], spans, spans[1:])]
    frames = _frames(points, chord)
    action = bpy.data.actions.new(arm.name + "_" + limb["name"] + "_membrane_fold")
    channels = []
    previous = [None] * len(points)
    for i in guides:
        path = arm.pose.bones[names[i]].path_from_id()
        channels.append([action.fcurves.new(path + "." + prop, index=k)
                         for prop, count in (("location", 3), ("rotation_quaternion", 4), ("scale", 3))
                         for k in range(count)])
    # The control pose is an ordinary Blender action constraint. Its sampled local
    # transforms survive .blend saves and are sampled as joint TRS in glTF clips.
    steps = 16
    for step in range(2 * steps + 1):
        excursion = (step - steps) / steps
        u = max(0.0, excursion)
        transforms = [Matrix.Identity(4)]
        for center, axis, (low, high) in zip(points[1:], hinges, ranges):
            angle = abs(excursion) * (high if excursion >= 0 else low)
            pivot = Matrix.Translation(center)
            transforms.append(transforms[-1] @ pivot @ Matrix.Rotation(angle, 4, axis) @ pivot.inverted())
        transforms.append(transforms[-1])
        centers = [m @ p for m, p in zip(transforms, points)]
        for k in (1, 3):
            # Round the two acute corners of the skin envelope as digit and elbow close.
            centers[k] = centers[k].lerp((centers[k - 1] + centers[k + 1]) * .5, .5 * u)
        direction = chord * math.cos(u * math.pi / 2) - dorsal * math.sin(u * math.pi / 2)
        for k, target in enumerate(_frames(centers, direction)):
            # Turn the trailing web out of the flexion plane and gather its chord.
            basis = target @ Matrix.Diagonal((1, 1, 1 - .55 * u)) @ frames[k].transposed()
            skin = basis.to_4x4()
            skin.translation = centers[k] - basis @ points[k]
            local = rests[k].inverted() @ transforms[k].inverted() @ skin @ rests[k]
            loc, quat, scale = local.decompose()
            if previous[k] is not None:
                quat.make_compatible(previous[k])
            previous[k] = quat
            for curve, value in zip(channels[k], (*loc, *quat, *scale)):
                curve.keyframe_points.insert(step, value, options={'FAST'}).interpolation = 'LINEAR'
    for curve in action.fcurves:
        curve.update()
    return action, hinges, ranges, 2 * steps


def install(arm, limb, names, guides, chord, dorsal):
    action, axes, ranges, steps = _fold_action(arm, limb, names, guides, chord, dorsal)
    # Measure signed hinge excursions in bone-local space. A twist about a
    # different axis (e.g. the shoulder turning the wing against the flank)
    # must not trigger the concerted closing pose.
    driver_bone = arm.pose.bones[names[limb["bones"][0]]]
    driver_bone["membrane_fold"] = 0.0
    driver = driver_bone.driver_add('["membrane_fold"]').driver
    for k, (axis, (low, high)) in enumerate(zip(axes, ranges), 1):
        name = names[limb["bones"][k]]
        local = arm.data.bones[name].matrix_local.to_3x3().inverted() @ axis
        # Keep each signed quaternion projection in its own simple Blender
        # expression (drivers are limited to 256 bytes). No Python callback
        # or trusted script execution is required when reopening the rig.
        prop = f"fold_hinge_{k}"
        driver_bone[prop] = 0.0
        hinge = driver_bone.driver_add(f'["{prop}"]').driver
        for component in "WXYZ":
            var = hinge.variables.new()
            var.name = component.lower()
            var.type = 'TRANSFORMS'
            target = var.targets[0]
            target.id = arm
            target.bone_target = name
            target.transform_type = "ROT_" + component
            target.rotation_mode = 'QUATERNION'
            target.transform_space = 'LOCAL_SPACE'
        dot = "+".join(f"{value:.8f}*{component}" for value, component in zip(local, "xyz"))
        # q and -q represent the same orientation, including in imported clips.
        hinge.expression = (f"2*atan2(({dot})*(1 if w>=0 else -1),abs(w))"
                            f"/({high:.8f} if ({dot})*w>=0 else {max(-low, 1e-5):.8f})")
        var = driver.variables.new()
        var.name = f"h{k}"
        var.targets[0].id = arm
        var.targets[0].data_path = driver_bone.path_from_id(f'["{prop}"]')
    driver.expression = 'max(0,min(1,h1,h2,h3))+min(0,max(-1,h1,h2,h3))'
    for i in guides:
        constraint = arm.pose.bones[names[i]].constraints.new('ACTION')
        constraint.name = "Gather membrane along finger spars"
        constraint.action = action
        constraint.use_eval_time = True
        constraint.frame_start = 0
        constraint.frame_end = steps
        driver = constraint.driver_add("eval_time").driver
        var = driver.variables.new()
        var.name = 'fold'
        var.targets[0].id = arm
        var.targets[0].data_path = driver_bone.path_from_id('["membrane_fold"]')
        driver.expression = "(fold+1)*0.5"
