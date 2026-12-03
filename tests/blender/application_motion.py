"""Exercise one use case per application through the shipped rig, deck and GLB paths.

blender -b -t 4 --python-exit-code 1 -P tests/blender/application_motion.py
"""
import json
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch

import bpy
import numpy as np

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from globberator import animation_catalog, baker, builder, export, library_motion
from globberator.cli import build, reset
from tests import rigs


def attach(recipe, part, **placement):
    return rigs._build(recipe, [{"op": "add_part", "uid": part, "part": part, **placement}])


def cases():
    biped = attach(rigs.humanoid(), "mouth_jaws", u=.97, theta=-90)
    claw = rigs.clawed_hexapod()
    bird = dict(rigs.winged_biped(), locomotion="flight")
    water = attach(rigs.metaball_swimmer(), "hinged_gill_cover", u=.8, theta=0)
    glider = attach(dict(rigs.quadruped(), locomotion="flight"), "multianchor_glide_membrane")
    fish = attach(dict(water, locomotion="axial_lateral"), "mouth_jaws", u=.95, theta=-90)
    fish["parts"] = [p for p in fish["parts"] if p["part"] != "flukes_cetacean"]
    bell = attach(rigs.legless(), "bell_radial")
    # List the open studies alongside the closest playable control. This keeps
    # a passing control from being mistaken for coverage of the missing action.
    yield "braking", rigs.quadruped(), "walk_halt", "hoofed_quadruped.walk_halt"
    yield "many-legged gait", rigs.legged(4), "walk", None
    yield "landing", biped, "landing", "biped.landing"
    yield "feeding", biped, "hand_feed", "biped.bite"
    yield "suction feeding", fish, "suction_feed", "fish.suction_feed"
    yield "pecking", attach(bird, "mouth_jaws", u=.95, theta=-90), "peck", "bird.peck_food"
    yield "startle", biped, "startle", "biped.startle"
    yield "quadruped startle", rigs.quadruped(), "startle", "hoofed_quadruped.flinch"
    yield "digit curl", biped, "grasp", None
    yield "solid claw", claw, "grasp", None
    yield "metaball claw", dict(claw, construction="metaball"), "grasp", None
    yield "finger regrip", biped, "regrip", None
    yield "winged glide", bird, "glide", "glider.glide"
    swimmer = rigs.metaball_swimmer()
    swimmer["parts"] = [p for p in swimmer["parts"] if p["part"] != "fin_paired"]
    flippers = rigs._build(swimmer, [{"op": "add_limb", "uid": "flipper", "family": "avian_swim_flipper",
                                      "u": .7, "theta": -45}])
    yield "limb banking", flippers, "swim_turn", "cetacean.flipper_bank_left"
    yield "perch grip", claw, "regrip", "climber.wall_reacquire"
    yield "gliding", glider, "glide", "glider.glide"
    yield "takeoff", bird, "takeoff", "bird.perch_push_takeoff"
    yield "ear orientation", rigs.quadruped(), "scan", "hoofed_quadruped.scan"
    yield "sensing", bird, "scan", "bird.scan"
    yield "display", attach(rigs.legless(), "cervical_rib_hood"), "display", None
    yield "ventilation", water, "swim", None
    yield "steering", water, "swim_turn", "cetacean.flipper_bank_left"
    yield "axial travel", dict(rigs.legless(), locomotion="crawl"), "crawl", "serpentine.bottom_slither"
    yield "coiling", dict(rigs.legless(), locomotion="crawl"), "coil", None
    yield "radial reaction", bell, "rim_retract", "radial.local_rim_retract"
    yield "radial movement", bell, "bell_pulse", "radial.bell_pulse"


def probe(path, clip, rig, joint=None):
    """Measure evaluated mesh samples after loading just the exported clip."""
    reset()
    bpy.ops.import_scene.gltf(filepath=str(path))
    arm, = (o for o in bpy.context.scene.objects if o.type == "ARMATURE")
    track, = arm.animation_data.nla_tracks
    assert track.name == clip, (track.name, clip)
    arm.animation_data.action = None
    arm.animation_data.use_nla = True
    track.mute = False
    meshes = baker.skinned_meshes(arm)
    indices = {}
    parent = None
    for obj in meshes:
        if joint:
            group = obj.vertex_groups.get(joint)
            if group is None:
                continue
            parent = arm.pose.bones[joint].parent
            ids = [v.index for v in obj.data.vertices
                   if any(w.group == group.index and w.weight > .99 for w in v.groups)]
        else:
            ids = list(range(len(obj.data.vertices)))
        if ids:
            indices[obj] = ids[::max(1, len(ids) // 128)]
    assert indices, (clip, joint)
    samples, tracks, hinge_keys = [], [], []
    names = rig["names"]
    legs = [l for l in rig["limbs"] if l["role"] == "leg"]
    arms = [l for l in rig["limbs"] if l["role"] == "arm"]
    if clip == "suction_feed":
        jaw = next(h for p in rig["parts"] for h in p["jaws"] if h["role"] == "jaw")
        cover = next(h for p in rig["parts"] for h in p["jaws"] if h["role"] == "gill")
        feed_bones = [jaw["bone"], cover["bone"]] + [p["bone"] for p in rig["parts"] if p["cap"] == "paddle"]
        feed_angles = []
    first, last = (track.strips[0].frame_start, track.strips[-1].frame_end)
    frames = np.arange(first, last + 1) if clip == "regrip" else np.linspace(first, last, 13)
    membrane = next((p for p in rig["parts"] if p["part"] == "multianchor_glide_membrane"), None)
    seats = []
    if clip == "glide" and membrane:
        assert len(membrane["membrane_guides"]) == 4
        for guide, seat in membrane["membrane_guides"]:
            obj = next(obj for obj in meshes if obj.vertex_groups.get(names[guide]))
            group = obj.vertex_groups[names[guide]]
            vertices = [v.index for v in obj.data.vertices
                        if any(w.group == group.index and w.weight > .9 for w in v.groups)]
            seats.append((obj, vertices, names[seat]))
    for frame in frames:
        bpy.context.scene.frame_set(int(frame), subframe=frame % 1)
        dg = bpy.context.evaluated_depsgraph_get()
        points = []
        for obj, vertices, seat in seats:
            evaluated = obj.evaluated_get(dg)
            pivot = arm.matrix_world @ arm.pose.bones[seat].head
            gap = min((evaluated.matrix_world @ evaluated.data.vertices[i].co - pivot).length for i in vertices)
            assert gap < .03 * rig["leg_len"], (clip, seat, frame, gap)
        for obj, ids in indices.items():
            mesh = obj.evaluated_get(dg)
            matrix = mesh.matrix_world
            if parent:
                matrix = (arm.matrix_world @ parent.matrix).inverted() @ matrix
            points.extend(tuple(matrix @ mesh.data.vertices[i].co) for i in ids)
        if clip == "regrip":
            hinges = [arm.pose.bones[names[l["jaws"][0]["bone"]]] for l in sorted(arms, key=lambda l: l["side"])]
            hinge_keys.append([tuple((bone.parent.matrix.inverted() @ bone.matrix).to_quaternion()) for bone in hinges])
        if clip == "suction_feed":
            feed_angles.append([arm.pose.bones[names[b]].matrix_basis.to_quaternion().angle for b in feed_bones])
        samples.append(points)
        tracks.append([tuple(arm.matrix_world @ arm.pose.bones[n].head) for n in names])
    data = np.asarray(samples)
    assert np.isfinite(data).all()
    excursion = float(np.linalg.norm(data - data[0], axis=2).max())
    assert excursion > 1e-5, (clip, joint, excursion)
    trajectory = np.asarray(tracks)
    if clip in ("landing", "startle"):
        feet = trajectory[:, [l["bones"][-1] for l in legs]]
        drift = np.linalg.norm(feet - feet[0], axis=2).max()
        assert drift < .05 * rig["leg_len"], (clip, "support drift", drift)
    elif clip == "regrip":
        support = next(l for l in arms if l["side"] < 0)
        wrist = trajectory[:, support["bones"][-1]]
        drift = np.linalg.norm(wrist - wrist[0], axis=1).max()
        assert drift < .025 * support["length"], ("support wrist drift", drift)
        q = np.asarray(hinge_keys)
        def angles(a, b):
            return 2 * np.arccos(np.clip(abs((a * b).sum(axis=-1)), 0., 1.))
        assert angles(q[0], q[-1]).max() < .002
        boundary_steps = angles(q[0], q[1]), angles(q[-2], q[-1])
        assert np.max(boundary_steps) < .06, (first, last, boundary_steps)
        mid = q[len(q) // 2]
        assert angles(q[0, 0], mid[0]) > .002, "support hinge must engage"
        assert angles(q[len(q) // 3: 2 * len(q) // 3, 0], mid[0]).max() < .002
        assert angles(q[len(q) // 6, 1], mid[1]) > .15, "free hinge must release"
    elif clip == "suction_feed":
        angles = np.asarray(feed_angles)
        assert angles.shape[1] >= 4, "Expected mouth, gill cover and bilateral fins"
        gape, outflow = angles[:, 0], angles[:, 1]
        brace = angles[:, 2:]
        assert np.argmax(gape) < np.argmax(outflow) and outflow.max() > .15
        assert brace[np.argmax(gape)].min() > .25 and brace[-1].max() < .01
    elif clip == "hand_feed":
        jaw = next(p for p in rig["parts"] if p["cap"] == "mouth")
        distance = np.linalg.norm(trajectory[:, arms[0]["bones"][-1]] - trajectory[:, jaw["bone"]], axis=1)
        assert distance.min() < .85 * distance[0], ("hand approach", distance)
    elif clip == "takeoff":
        feet = trajectory[:, [l["bones"][-1] for l in legs], 2]
        assert (feet[-1] - feet[0]).min() > .02 * rig["leg_len"], ("release", feet)
    elif clip == "bell_pulse":
        widths = np.ptp(data[:, :, 0], axis=1)
        assert widths.min() < .90 * widths[0] and abs(widths[-1] - widths[0]) < .01 * widths[0]
    elif clip == "rim_retract":
        x = data[0, :, 0]
        displacement = np.linalg.norm(data - data[0], axis=2)
        assert displacement[:, x < np.median(x)].max() < 1e-4
        assert displacement[:, x > np.quantile(x, .9)].max() > .02 * np.ptp(x)
        assert displacement[-1].max() < 1e-4
    elif clip == "coil":
        ends = trajectory[:, rig["spine"][-1]] - trajectory[:, rig["spine"][0]]
        distances = np.linalg.norm(ends, axis=1)
        assert distances.min() < .65 * distances[0], ("axial curvature", distances)
    return excursion


def check_baked_contacts(result, clip, length):
    errors = []
    class Contacts:
        def add(self, animator):
            errors.append([(animator.posed_sole(leg) - leg["plant"]).length / max(.01, leg["length"])
                           for leg in animator.legs if not leg["swinging"]])

    rig = result["rig"]
    baker._record(result["armature"], rig, clip, tracker=Contacts())
    report = library_motion._contact_check(rig, clip, length)
    # The baker includes the terminal key. The contact report samples each interval start.
    samples = [error for frame in errors[:-1] for error in frame]
    assert report["stance_samples"] == len(samples)
    assert report["max_drift_leg_lengths"] == round(max(samples), 5)


def run(directory):
    catalog = {e["id"]: e for e in animation_catalog.load_catalog()}
    for name, recipe, clip, entry_id in cases():
        reset()
        if name == "finger regrip":
            weight_digits = builder.Builder.weight_digits
            def preallocate_groups(instance, obj, palm, digits):
                for digit in digits:
                    obj.vertex_groups.new(name=instance.names[digit])
                weight_digits(instance, obj, palm, digits)
                assert all(obj.vertex_groups.get(instance.names[d] + ".001") is None for d in digits)
            with patch.object(builder.Builder, "weight_digits", preallocate_groups):
                result = build(recipe, "preview")
        else:
            result = build(recipe, "preview")
        rig = result["rig"]
        decks = library_motion.find_archetypes(rig, recipe)
        entry = catalog[entry_id] if entry_id else None
        listing = library_motion.list_entries(result, [], None)
        assert clip in listing["native_clips"], (name, clip, decks)
        status = "native"
        if entry:
            status = library_motion.list_entries(result, [entry], entry["archetype"])["entries"][0]["status"]
            if entry.get("native_clip") == clip:
                assert status == "ready", (entry_id, status, decks)
        joint = None
        if clip == "grasp":
            gripper = next(l for l in rig["limbs"] if l["jaws"])
            joint = rig["names"][gripper["jaws"][0]["bone"]]
        elif name == "ear orientation":
            ear = next(p for p in rig["parts"] if p["part"] == "ear_pinna")
            joint = rig["names"][ear["bone"]]
        elif clip == "display":
            hood = next(p for p in rig["parts"] if p["part"] == "cervical_rib_hood")
            joint = rig["names"][hood["bone"]]
        elif clip in ("peck", "suction_feed"):
            mouth = next(p for p in rig["parts"] if p["cap"] == "mouth")
            joint = rig["names"][mouth["jaws"][0]["bone"]]
        elif name == "ventilation":
            cover = next(p for p in rig["parts"] if p["part"] == "hinged_gill_cover")
            joint = rig["names"][cover["jaws"][0]["bone"]]
        travel_report = {}
        lengths = baker.bake_all(result["armature"], [clip], travel=travel_report)
        if clip in ("landing", "startle", "peck", "scan", "hand_feed"):
            check_baked_contacts(result, clip, lengths[clip])
        if clip == "walk_halt":
            poses, _, _, _ = baker._record(result["armature"], rig, clip)
            assert all(p[name][1].dot(n[name][1]) >= 0 for p, n in zip(poses, poses[1:]) for name in p)
            course = np.asarray(travel_report[clip]["samples"])
            assert course[-1, 2] > 0 and np.allclose(course[-3:, :], course[-1, :])
            contacts = library_motion._contact_check(rig, clip, lengths[clip])
            assert contacts["status"] == "pass", contacts
        elif clip == "swim_turn":
            assert abs(travel_report[clip]["samples"][-1][3] - 30) < .01
        path = directory / (clip + ".glb")
        export.export(result, str(path), "glb")
        travel = probe(path, clip, rig, joint)
        if name == "digit curl":
            # Track distal skin in the proximal phalanx's frame. Curling the
            # whole finger rigidly at the knuckle has zero excursion here.
            finger = next(l for l in rig["limbs"] if l["tip"] == "hand_basic")
            proximal = rig["names"].index(finger["name"] + "_middle")
            distal = rig["names"].index(finger["name"] + "_middle_distal")
            length = np.linalg.norm(np.asarray(rig["rest"][proximal]) - rig["rest"][distal])
            curl = probe(path, clip, rig, rig["names"][distal])
            assert curl > .35 * length, ("middle finger curl", curl, length)
        print(json.dumps(dict(application=name, study=entry_id, status=status, decks=decks,
                              exported=clip, joint=joint, sampled_excursion=round(travel, 6))), flush=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(tmp))
