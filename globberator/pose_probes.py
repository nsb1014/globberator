"""Build-local expectations for NLA playback, surface witnesses and intended contacts."""
import math

import bpy
import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree


def bound_curves(arm, strip):
    action = strip.action
    if strip.mute or action is None:
        return []
    if getattr(action, "is_action_layered", False):
        slot = strip.action_slot
        if slot is None:
            return []
        curves = [curve for layer in action.layers for keystrip in layer.strips
                  for bag in keystrip.channelbags if bag.slot_handle == slot.handle
                  for curve in bag.fcurves]
    else:
        curves = getattr(action, "fcurves", ())
    bound = []
    for curve in curves:
        if curve.mute or not (curve.keyframe_points or curve.sampled_points):
            continue
        try:
            arm.path_resolve(curve.data_path)
        except ValueError:
            continue
        bound.append(curve)
    return bound


def binding_problem(arm, track):
    if not track.strips:
        return "empty track"
    if any(not bound_curves(arm, strip) for strip in track.strips):
        return "no active channels bound to target in strip"
    return None


def constant_pose(arm, track):
    """Certify simple constant keys. More complex animation needs a targeted playback check."""
    if len(track.strips) != 1:
        return False
    strip = track.strips[0]
    if strip.use_animated_influence or strip.blend_in or strip.blend_out:
        return False
    for curve in bound_curves(arm, strip):
        if curve.modifiers or curve.sampled_points:
            return False
        values = [key.co.y for key in curve.keyframe_points]
        values.extend(v.y for key in curve.keyframe_points if key.interpolation == "BEZIER"
                      for v in (key.handle_left, key.handle_right))
        if max(values) - min(values) > 1e-7:
            return False
    return True


def activate_track(arm, track):
    """Activate an isolated NLA track after validating its strip binding."""
    track.mute = False
    _refresh(arm, track)


def _refresh(arm, track):
    # A freshly opened scene can keep evaluating whichever track it started
    # with after mutes change. Refresh the action relation, then evaluate the
    # strip itself so offsets, scale and the imported slot remain in effect.
    # Tagging the armature for an update is not enough.
    animation = arm.animation_data
    if track.strips and getattr(track.strips[0], "action_slot", None) is not None:
        animation.action = track.strips[0].action
        animation.action_slot = track.strips[0].action_slot
        animation.action = None


def play_only(arm, track):
    """Leave one NLA track playing, or none. An active action keeps playing."""
    animation = arm.animation_data
    if animation is None:
        return
    for other in animation.nla_tracks:
        other.mute = other != track
    if animation.action is None and animation.nla_tracks:
        _refresh(arm, track or animation.nla_tracks[0])


def intersection_pairs(shells, points):
    pairs = set()
    for name, index, vertices, faces in shells:
        tree = BVHTree.FromPolygons(points[index][vertices].tolist(), faces, all_triangles=True)
        for a, b in tree.overlap(tree):
            if a < b and set(faces[a]).isdisjoint(faces[b]):
                pairs.add((name, a, b))
    return pairs


def prepare_witnesses(specs, arm, objects, rest):
    """Locate a landmark by world rest position so vertex IDs may change on export."""
    witnesses = []
    for spec in specs:
        item = {"spec": spec, "samples": []}
        mesh = next((i for i, obj in enumerate(objects) if obj.name == spec.get("mesh")), None)
        if "mesh" in spec and mesh is not None:
            distances = np.linalg.norm(rest[mesh] - spec["rest_position"], axis=1)
            item["mesh_index"], item["vertex"] = mesh, int(distances.argmin())
        elif "bone" not in spec or arm.pose.bones.get(spec["bone"]) is None:
            item["status"] = "missing witness"
        if "carrier" in spec and arm.pose.bones.get(spec["carrier"]) is None:
            item["status"] = "missing carrier"
        witnesses.append(item)
    return witnesses


def sample_witnesses(witnesses, arm, posed, frame):
    for item in witnesses:
        spec = item["spec"]
        if "status" in item or not (spec.get("start", -math.inf) <= frame <= spec.get("end", math.inf)):
            continue
        if "mesh_index" in item:
            point = Vector(posed[item["mesh_index"]][item["vertex"]])
        else:
            bone = arm.pose.bones[spec["bone"]]
            point = arm.matrix_world @ bone.tail
        if "carrier" in spec:
            point = (arm.matrix_world @ arm.pose.bones[spec["carrier"]].matrix).inverted_safe() @ point
        item["samples"].append({"frame": frame, "position": list(point)})


def finish_witnesses(witnesses):
    for item in witnesses:
        if not item["samples"]:
            item.setdefault("status", "no samples in interval")
            continue
        path = np.asarray([s["position"] for s in item["samples"]])
        excursion = float(np.linalg.norm(path - path[0], axis=1).max())
        spec = item["spec"]
        item.update(excursion=excursion, status="measured")
        if excursion > spec.get("max_drift", math.inf) or excursion < spec.get("min_travel", 0):
            item["status"] = "review"
    return witnesses


def surface_landmarks(rest, points, edges, mask, requested, tree):
    """Pair rest and posed coordinates, sampling every flagged edge and distributed controls."""
    if requested is None:
        controls = np.linspace(0, len(rest) - 1, min(8, len(rest)), dtype=int)
        indices = np.unique(np.r_[controls, edges[mask].ravel()])
    else:
        _, indices = tree.query(requested)
    return {"rest": rest[indices].tolist(), "posed": points[indices].tolist()}


def stance_contacts(meshes, start, manifest):
    # Probe actual rigidly weighted sole vertices in the imported neutral mesh.
    # Each demo has rigid hooves/tips. Empty groups fail instead of silently skipping a foot.
    points = {bone: [] for bone in manifest["legs"]}
    for mesh in meshes:
        for v in mesh.data.vertices:
            if len(v.groups) != 1 or v.groups[0].weight < 0.999:
                continue
            bone = mesh.vertex_groups[v.groups[0].group].name
            if bone in points:
                points[bone].append((mesh, v.index, mesh.matrix_world @ v.co))
    missing = [bone for bone, vertices in points.items() if not vertices]
    if missing:
        return {"status": "unavailable", "missing_rigid_supports": missing}
    flat = {bone: min(vertices, key=lambda p: p[2].z) for bone, vertices in points.items()}
    toes = {bone: min((p for p in vertices if p[2].z <= flat[bone][2].z + 1e-5), key=lambda p: p[2].y)
            for bone, vertices in points.items()}
    probes = {bone: item[:2] for bone, item in flat.items()}
    starts, peak, worst_y, worst_slip = {}, dict.fromkeys(probes, 0.0), 0., 0.
    scene = bpy.context.scene
    findings = []
    for frame in manifest["frames"]:
        number = start + frame["time"] * scene.render.fps / scene.render.fps_base
        scene.frame_set(int(number), subframe=number % 1)
        dg = bpy.context.evaluated_depsgraph_get()
        x, y, z = frame["travel"]
        for bone, (mesh, index) in probes.items():
            rolling = bone in frame.get("toe_stance", [])
            if rolling:
                mesh, index, _ = toes[bone]
            ob = mesh.evaluated_get(dg)
            p = ob.matrix_world @ ob.data.vertices[index].co + Vector((x, -z, y))
            length = manifest["legs"][bone]
            if bone in frame["stance"]:
                height = abs(p.z) / length
                drift = (p - starts.setdefault((bone, rolling), p.copy())).length / length
                worst_y = max(worst_y, height)
                worst_slip = max(worst_slip, drift)
                if max(height, drift) > .05:
                    findings.append({"bone": bone, "mesh": mesh.name, "vertex": index, "frame": number,
                                     "height_leg_lengths": height, "drift_leg_lengths": drift})
            else:
                starts.pop((bone, False), None)
                starts.pop((bone, True), None)
                peak[bone] = max(peak[bone], p.z / length)
    return {"status": "measured", "tolerance_leg_lengths": .05, "findings": findings, "stance_height": worst_y, "stance_drift": worst_slip, "swing_clearance": peak}


def bend_progression(arm, chains, frames, rotations, heads):
    names = [bone.name for bone in arm.pose.bones]
    result = []
    for chain in chains:
        missing = [name for name in chain if name not in names]
        if missing or not chain:
            result.append({"chain": chain, "status": "unavailable", "missing": missing})
            continue
        ids = [names.index(name) for name in chain]
        q = np.asarray(rotations)[:, ids]
        rest = []
        for name in chain:
            bone = arm.data.bones[name]
            matrix = bone.parent.matrix_local.inverted_safe() @ bone.matrix_local if bone.parent else bone.matrix_local
            rest.append(list(matrix.to_quaternion().normalized()))
        angles = 2 * np.arccos(np.clip(abs((q * rest).sum(axis=-1)), 0, 1))
        result.append({"chain": chain, "status": "measured", "frames": frames,
                       "bend_degrees_from_rest": np.rad2deg(angles).tolist(),
                       "last_joint_world_path": np.asarray(heads)[:, ids[-1]].tolist()})
    return result
