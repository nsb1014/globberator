"""Optional additive FK controls for a verified dense Rust import."""
import json
import math
from pathlib import Path


def chains_from_metadata(extras, bones):
    rig = json.loads(extras.get("rigJson", "{}"))
    if (rig.get("version"), rig.get("units"), rig.get("up"), rig.get("forward")) != (1, "m", "+Y", "+Z"):
        raise ValueError("Controls require version 1 metre-space Rust rig metadata")
    ids, targets = set(), set()
    for chain in rig["chains"]:
        key = chain["id"]
        names = chain["bones"]
        if not key or key in ids or len(names) < 2 or len(names) != len(chain["joints"]):
            raise ValueError(f"Invalid chain {key}")
        ids.add(key)
        parent = chain["owner"]
        for name, point in zip(names, chain["joints"]):
            if name in targets or name not in bones or not bones[name].parent or bones[name].parent.name != parent:
                raise ValueError(f"Invalid attachment {key}/{name} to {parent}")
            if len(point) != 3 or not all(math.isfinite(x) for x in point):
                raise ValueError(f"Invalid joint {key}/{name}")
            targets.add(name)
            parent = name
        for axis in chain.get("axes") or []:
            if axis is not None and (len(axis) != 3 or not math.isclose(math.hypot(*axis), 1, abs_tol=0.001)):
                raise ValueError(f"Invalid hinge axis on {key}")
    if not ids:
        raise ValueError("No articulated limb chains for FK controls")
    return rig["chains"]


def _sampler(scene, arm):
    """Use the same deform channels and landmark indices across control removal."""
    import bpy
    import numpy as np

    mesh, = (obj for obj in scene.objects if obj.type == "MESH" and obj.find_armature() == arm)
    names = [b.name for b in arm.data.bones if b.use_deform]

    def snapshot(time):
        scene.frame_set(math.floor(time), subframe=float(time % 1))
        dep = bpy.context.evaluated_depsgraph_get()
        obj = arm.evaluated_get(dep)
        poses = np.array([obj.pose.bones[n].matrix for n in names])
        verts = mesh.evaluated_get(dep).data.vertices
        points = np.array([verts[i].co for i in range(0, len(verts), max(1, len(verts)//64))])
        return np.concatenate((poses.ravel(), points.ravel()))

    return snapshot


def create(source, baseline, output):
    """Keep the original actions on deform bones. Local offsets are zero at rest."""
    import bpy
    import numpy as np
    from .glb import Glb

    output = Path(output)
    if output.exists():
        raise ValueError(f"Controls copy exists at {output}")
    bpy.ops.wm.open_mainfile(filepath=str(baseline))
    scene = bpy.context.scene
    arm, = (obj for obj in scene.objects if obj.type == "ARMATURE")
    chains = chains_from_metadata(Glb(source).scene_extras()["globberator"], arm.data.bones)
    snapshot = _sampler(scene, arm)

    def samples():
        tracks = list(arm.animation_data.nla_tracks) if arm.animation_data else []
        saved = [t.mute for t in tracks]
        frame = scene.frame_current
        try:
            for track in [None, *tracks]:
                for bone in arm.pose.bones:
                    bone.matrix_basis.identity()
                for t in tracks:
                    t.mute = t != track
                start, end = (track.strips[0].frame_start, track.strips[0].frame_end) if track else (0, 0)
                for time in np.linspace(start, end, 9 if track else 1):
                    yield snapshot(time)
        finally:
            for track, mute in zip(tracks, saved):
                track.mute = mute
            scene.frame_set(frame)

    before = list(samples())
    bpy.context.view_layer.objects.active = arm
    arm.select_set(True)
    bpy.ops.object.mode_set(mode="EDIT")
    pairs = []
    for chain in chains:
        for name in chain["bones"]:
            bone = arm.data.edit_bones[name]
            control = arm.data.edit_bones.new("FK_" + name)
            control.head, control.tail, control.roll = bone.head.copy(), bone.tail.copy(), bone.roll
            control.use_deform = False
            control.parent = bone.parent
            pairs.append((name, control.name, chain["id"]))
    bpy.ops.object.mode_set(mode="POSE")
    for name, control, key in pairs:
        handle = arm.pose.bones[control]
        handle["chain"] = key
        handle.color.palette = "THEME04"
        handle.lock_location = handle.lock_scale = (True, True, True)
        link = arm.pose.bones[name].constraints.new("COPY_ROTATION")
        link.target, link.subtarget = arm, control
        link.target_space = link.owner_space = "LOCAL"
        link.mix_mode = "AFTER"
    bpy.ops.object.mode_set(mode="OBJECT")
    after = list(samples())
    error = float(np.max(np.abs(np.array(before) - np.array(after))))
    if not math.isfinite(error) or error > 1e-5:
        raise ValueError(f"Neutral FK offsets changed the sampled pose or skin by {error}")
    # Bake in memory with the offsets neutral. Keep the editable NLA tracks
    # and constraints in the saved copy, discarding only temporary actions.
    rebakes = {}
    ad = arm.animation_data
    if ad:
        tracks = list(ad.nla_tracks)
        saved = [t.mute for t in tracks]
        original, frame = ad.action, scene.frame_current
        try:
            ad.action = None
            for track in tracks:
                for t in tracks:
                    t.mute = t != track
                for bone in arm.pose.bones:
                    bone.matrix_basis.identity()
                start = math.ceil(track.strips[0].frame_start)
                end = math.floor(track.strips[-1].frame_end)
                if end < start:
                    raise ValueError(f"No integer frames in {track.name}")
                times = range(start, end + 1)
                reference = [snapshot(t) for t in times]
                status = bpy.ops.nla.bake(frame_start=start, frame_end=end, step=1,
                    only_selected=False, visual_keying=True, clear_constraints=False,
                    use_current_action=False, bake_types={"POSE"})
                action = ad.action
                if "FINISHED" not in status or action is None or action == original:
                    raise ValueError(f"Could not rebake {track.name}")
                for t in tracks:
                    t.mute = True
                delta = float(np.max(np.abs(np.array(reference) - np.array([snapshot(t) for t in times]))))
                if not math.isfinite(delta) or delta > 1e-4:
                    raise ValueError(f"Rebake changed {track.name} by {delta}")
                rebakes[track.name] = {"frames": len(times), "maxDifference": delta}
                ad.action = None
                bpy.data.actions.remove(action)
        finally:
            ad.action = original
            for track, mute in zip(tracks, saved):
                track.mute = mute
            for bone in arm.pose.bones:
                bone.matrix_basis.identity()
            scene.frame_set(frame)
    bpy.ops.wm.save_as_mainfile(filepath=str(output))
    return {"blend": str(output), "fkBones": len(pairs), "samples": len(before), "maxDifference": error, "rebakes": rebakes}


def bake(source, output):
    """Bake keyed FK rotations into deform channels in a new copy."""
    import bpy
    import numpy as np
    from . import baker, toolkit

    output = Path(output).resolve()
    if output.exists():
        raise ValueError(f"Choose a new blend path, {output} already exists")
    if output.suffix.lower() != ".blend":
        raise ValueError("The bake destination must end in .blend")
    bpy.ops.wm.open_mainfile(filepath=str(Path(source).resolve()))
    scene = bpy.context.scene
    arm, = (obj for obj in scene.objects if obj.type == "ARMATURE")
    ad = arm.animation_data
    if not ad or ad.action or not ad.nla_tracks:
        raise ValueError("Store the edited keys in the imported clip tracks and exit tweak mode first")
    tracks = list(ad.nla_tracks)
    toolkit._check_exact_clips(arm, tracks)
    controls = {}
    for bone in arm.pose.bones:
        for link in bone.constraints:
            if (link.type == "COPY_ROTATION" and link.target == arm and link.subtarget.startswith("FK_")
                    and not arm.data.bones[link.subtarget].use_deform):
                controls[link.subtarget] = (bone, link)
    if not controls:
        raise ValueError("Expected an FK handoff copy")
    original = [(t, t.mute, t.is_solo) for t in tracks]
    snapshot = _sampler(scene, arm)
    reference = {}
    edited = {}
    for track in tracks:
        track.is_solo, track.mute = False, True
    for track in tracks:
        action = track.strips[0].action
        curves = baker.action_curves(action, arm)
        keyed = {key for key in controls if any(c.data_path.startswith(
            arm.pose.bones[key].path_from_id() + ".") for c in curves)}
        targets = [controls[k][0] for k in sorted(keyed)]
        fk_paths = tuple(arm.pose.bones[k].path_from_id() + "." for k in keyed)
        paths = {bone.path_from_id("rotation_quaternion") for bone in targets}
        if any(bone.rotation_mode != "QUATERNION" for bone in targets):
            raise ValueError(f"{track.name} needs quaternion deform channels")
        start, end = action.frame_range
        times = {float(p.co[0]) for c in curves for p in c.keyframe_points}
        times.update(range(math.ceil(start), math.floor(end) + 1))
        for bone in arm.pose.bones:
            bone.matrix_basis.identity()
        ad.action = action
        samples = []
        reference[track.name] = {}
        ordered = sorted(times)
        # Bound the interpolation interval for curved FK offsets. Leave
        # untouched actions at their imported key density.
        if keyed:
            for a, b in zip(ordered, ordered[1:]):
                steps = math.ceil((b - a) / 0.125)
                times.update(a + (b - a) * i / steps for i in range(1, steps))
            ordered = sorted(times)
        probes = {(a + b) / 2 for a, b in zip(ordered, ordered[1:])}
        for t in sorted(times | probes):
            reference[track.name][t] = snapshot(t)
            if t not in times:
                continue
            values = []
            for bone in targets:
                q = arm.convert_space(pose_bone=bone, matrix=bone.matrix,
                                      from_space="POSE", to_space="LOCAL").to_quaternion()
                if samples:
                    q.make_compatible(samples[-1][1][len(values)])
                values.append(q)
            samples.append((t, values))
        if not keyed:
            ad.action = None
            continue
        for curve in list(curves):
            if curve.data_path.startswith(fk_paths) or curve.data_path in paths:
                curves.remove(curve)
        # Individual keyframe_insert calls merge nearby subframes (e.g.
        # 3.0 and 3.0097). Create each channel once, then write exact times.
        channels = {}
        for i, bone in enumerate(targets):
            bone.rotation_quaternion = samples[0][1][i]
            bone.keyframe_insert(data_path="rotation_quaternion", frame=samples[0][0], group=bone.name)
            channels[bone.path_from_id("rotation_quaternion")] = i
        for curve in baker.action_curves(action, arm):
            if curve.data_path in channels:
                index = channels[curve.data_path]
                points = curve.keyframe_points
                points.add(len(samples) - 1)
                for point, (t, values) in zip(points, samples):
                    point.co = t, values[index][curve.array_index]
                    point.interpolation = "LINEAR"
        ad.action = None
        edited[track.name] = [b.name for b in targets]
    if not edited:
        raise ValueError("No keyed FK controls in clip actions")
    for bone, link in controls.values():
        bone.constraints.remove(link)
    bpy.context.view_layer.objects.active = arm
    arm.select_set(True)
    bpy.ops.object.mode_set(mode="EDIT")
    for key in controls:
        arm.data.edit_bones.remove(arm.data.edit_bones[key])
    bpy.ops.object.mode_set(mode="OBJECT")
    for bone in arm.pose.bones:
        bone.matrix_basis.identity()
    checks = {}
    for track in tracks:
        ad.action = track.strips[0].action
        expected = reference[track.name]
        worst = 0.
        for t, before in expected.items():
            delta = float(np.max(np.abs(snapshot(t) - before)))
            if not math.isfinite(delta) or delta > 1e-4:
                raise ValueError(f"FK bake changed {track.name} at frame {t} by {delta}")
            worst = max(worst, delta)
        checks[track.name] = {"samples": len(expected), "maxDifference": worst}
        ad.action = None
        for bone in arm.pose.bones:
            bone.matrix_basis.identity()
    for track, mute, solo in original:
        track.mute, track.is_solo = mute, solo
    scene.frame_set(scene.frame_start)
    bpy.ops.wm.save_as_mainfile(filepath=str(output))
    return {"blend": str(output), "edited": edited, "checks": checks}
