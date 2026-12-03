"""Skinning of articulated wing surfaces and embedded finger spars."""
import math

import bpy
import numpy as np
from mathutils import Matrix

from . import kit


def mantle_weights(span, stations, bones, hinges):
    """Carry the broad feather mantle through the elbow and wrist half-angles.

    A quadratic B-spline shares each cross-section among neighboring shafts and
    hinge guides. The weight gradient stays continuous on both sides of a pivot.
    """
    centers = (stations[:-1] + stations[1:]) * .5
    controls = np.sort(np.r_[centers, stations[1:-1]])
    owners = [b for pair in zip(bones, hinges) for b in pair] + [bones[-2]]
    positions = np.interp(span, controls, np.arange(len(controls)))
    result = []
    for position in positions:
        center = int(position + .5)
        d = position - center
        weights = (.5 * (.5 - d)**2, .75 - d*d, .5 * (.5 + d)**2)
        row = {}
        for index, weight in zip(range(center - 1, center + 2), weights):
            bone = owners[min(len(owners) - 1, max(0, index))]
            row[bone] = row.get(bone, 0.) + weight
        result.append(tuple(row.items()))
    return result


def spar_weights(vertices, joints, bones, radii, spars, fingers, thumb):
    """Blend the continuous carpus into each finger along its own centerline."""
    from .builder import joint_weights

    positions = np.asarray(vertices)
    paths = [joints[:3], thumb, *spars]
    distances = []
    for path in paths:
        a, b = np.asarray(path[:-1]), np.asarray(path[1:])
        span = b - a
        offsets = positions[:, None] - a
        t = np.einsum("nsc,sc->ns", offsets, span) / np.sum(span * span, axis=1)
        nearest = offsets - np.clip(t, 0., 1.)[:, :, None] * span
        distances.append(np.min(np.sum(nearest * nearest, axis=2), axis=1))
    squared = np.array(distances).T
    # A wrist-radius neighborhood spreads ownership across adjacent metacarpals.
    # The separated shafts carry a single bone farther out along the fingers.
    width = .8 * radii[2]
    shares = np.exp(-(squared - squared.min(axis=1)[:, None]) / width**2)
    shares /= shares.sum(axis=1)[:, None]
    distal = np.clip(np.linalg.norm(positions - joints[2], axis=1) / (5.75 * radii[2]), 0., 1.)
    distal *= distal * (3 - 2 * distal)
    shares *= distal[:, None]
    # The carpal center moves with the hand. Individual spars take over as
    # they emerge from that shared volume into the membrane.
    shares[:, 1] += 1. - distal
    arm = joint_weights(vertices, joints[:3], bones[:2], radii=radii[:3])
    rows = []
    for weights, forearm in zip(shares, arm):
        row = {bone: weight * weights[0] for bone, weight in forearm}
        row.update(zip([bones[2], *fingers[::2]], weights[1:]))
        largest = sorted(row.items(), key=lambda pair: pair[1], reverse=True)[:4]
        total = sum(w for _, w in largest)
        rows.append(tuple((b, w / total) for b, w in largest if w > 1e-8))
    return rows


def surface_weights(vertices, paths, span, chord, guides):
    """Bind the skin between the bent finger centerlines at each wrist radius."""
    wrist = np.asarray(paths[0][0])
    delta = np.asarray(vertices) - wrist
    xy = np.stack((delta @ span, -(delta @ chord)), axis=1)
    radius = np.linalg.norm(xy, axis=1)
    angle = np.arctan2(xy[:, 1], xy[:, 0])
    rays = []
    for path in paths:
        offsets = np.asarray(path[1:]) - wrist
        middle, end = np.stack((offsets @ span, -(offsets @ chord)), axis=1)
        segment = end - middle
        squared = np.dot(segment, segment)
        along = np.dot(middle, segment)
        # Intersection of a wrist-centered circle with the outer finger segment.
        t = (np.sqrt(np.maximum(0, along**2 + squared * (radius**2 - middle @ middle))) - along) / squared
        samples = middle + np.maximum(t, 0)[:, None] * segment
        rays.append(np.arctan2(samples[:, 1], samples[:, 0]))
    angles = np.stack(rays, axis=1)
    angle = np.where(angle < (angles[:, -1] + angles[:, 0]) / 2 - math.pi, angle + math.tau, angle)
    rows = []
    for theta, boundaries in zip(angle, angles):
        ray = np.interp(theta, boundaries, np.arange(len(guides)))
        k = min(int(ray), len(guides) - 2)
        t = ray - k
        weights = ((guides[k], 1 - t), (guides[k + 1], t))
        rows.append(tuple((b, w) for b, w in weights if w > 0))
    return rows


def _fold_action(arm, limb, names, chord, dorsal):
    points = [kit.to_blender(p) for p in limb["joints"]]
    spans = [b - a for a, b in zip(points, points[1:])]
    hinges = [a.cross(b).normalized() for a, b in zip(spans, spans[1:])]
    ranges = [(math.radians(low) - a.angle(b), math.radians(high) - a.angle(b))
              for (low, high), a, b in zip(limb["joint_limits"], spans, spans[1:])]
    action = bpy.data.actions.new(arm.name + "_" + limb["name"] + "_membrane_fold")
    finger_names = [names[i] for i in limb["finger_guides"]]
    # The visible leading finger follows the hand. Each successive finger
    # closes more of its angular separation from that leading finger.
    fan = []
    sign_axis = (points[-1] - points[2]).cross(chord).normalized()
    direction = (arm.data.bones[finger_names[0]].tail_local - points[2]).normalized()
    for k, name in enumerate(finger_names):
        bone = arm.data.bones[name]
        ray = (bone.tail_local - points[2]).normalized()
        separation = math.atan2(sign_axis.dot(direction.cross(ray)), direction.dot(ray))
        path = arm.pose.bones[name].path_from_id("rotation_quaternion")
        local = bone.matrix_local.to_3x3().inverted()
        arch_axis = local @ ray.cross(dorsal).normalized()
        fan.append((local @ sign_axis, separation, arch_axis, k % 2,
                    [action.fcurves.new(path, index=k) for k in range(4)]))
    # The control pose is an ordinary Blender action constraint. Its sampled local
    # transforms survive .blend saves and are sampled as joint TRS in glTF clips.
    steps = 16
    for step in range(2 * steps + 1):
        excursion = (step - steps) / steps
        u = max(0.0, excursion)
        for axis, separation, arch_axis, is_bay, curves in fan:
            angle = (-separation * .65 - math.radians(24)) * u
            sweep = Matrix.Rotation(angle, 3, axis)
            pleat = Matrix.Rotation(math.radians(4) * u * is_bay, 3, arch_axis)
            quat = (sweep @ pleat).to_quaternion()
            for curve, value in zip(curves, quat):
                curve.keyframe_points.insert(step, value, options={'FAST'}).interpolation = 'LINEAR'
    for curve in action.fcurves:
        curve.update()
    return action, hinges, ranges, 2 * steps


def install(arm, limb, names, medial, anchors, chord, dorsal):
    for guide, anchor in zip(medial, anchors):
        stretch = arm.pose.bones[names[guide]].constraints.new('STRETCH_TO')
        stretch.target = arm
        stretch.subtarget = names[anchor]
        stretch.rest_length = arm.data.bones[names[guide]].length
        stretch.volume = 'NO_VOLUME'
    action, axes, ranges, steps = _fold_action(arm, limb, names, chord, dorsal)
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
    for i in limb["finger_guides"]:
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
