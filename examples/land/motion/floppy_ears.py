"""Refine only the ear surfaces and their motion on a finished Beagle scene.

blender -b -t 3 --python-exit-code 1 -P floppy_ears.py -- RUNTIME FOUR_TRACK.blend OUTPUT
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import sys

import bpy
import numpy as np
from mathutils import Quaternion, Vector

SAMPLE_RATE = 240


def skull_path(arm, track, root_name, first, last, fps):
    """Read the authored skull, removing the rest transform of its carrier."""
    head = arm.pose.bones[root_name].parent
    inverse_rest = head.bone.matrix_local.inverted()
    for other in arm.animation_data.nla_tracks:
        other.mute = other != track
    scene = bpy.context.scene
    frames = np.linspace(first, last, round((last-first)*SAMPLE_RATE/fps)+1)
    matrices = []
    for frame in frames:
        whole = int(np.floor(frame))
        scene.frame_set(whole, subframe=float(frame-whole))
        matrices.append(np.asarray(head.matrix @ inverse_rest))
    return frames, np.asarray(matrices)


def key_rotations(curves, pb, frames, vectors):
    """Write local quaternions with continuous signs and shared precise time."""
    path = pb.path_from_id("rotation_quaternion")
    basis = pb.bone.matrix_local.to_quaternion().inverted()
    values = np.empty((len(frames), 4))
    for n, vec in enumerate(vectors):
        magnitude = float(np.linalg.norm(vec))
        q = Quaternion(basis @ Vector(vec/magnitude), magnitude) if magnitude > 1e-9 else Quaternion()
        values[n] = np.asarray(q)
        if n and values[n] @ values[n-1] < 0.:
            values[n] *= -1.
    for channel in range(4):
        old = curves.find(path, index=channel)
        if old:
            curves.remove(old)
        curve = curves.new(path, index=channel)
        curve.keyframe_points.add(len(frames))
        curve.keyframe_points.foreach_set("co", np.column_stack([frames,values[:,channel]]).ravel())
        for key in curve.keyframe_points:
            key.interpolation = "LINEAR"
        curve.update()


def build(source, output):
    from ear_response import response
    from ear_shape import install
    from globberator import asset_audit, baker, export, library_motion
    from viewport import configure

    scene = bpy.context.scene
    arm, = [o for o in scene.objects if o.type == "ARMATURE"]
    parts, = [o for o in scene.objects if o.type == "MESH" and "parts" in o.name.lower()]
    skin, = [o for o in scene.objects if o.type == "MESH" and "skin" in o.name.lower()]
    base = json.loads(source.with_suffix(".report.json").read_text())
    options = json.loads((source.parent/"expectations.json").read_text())
    fps = scene.render.fps
    if fps != 30 or set(base["clips"]) != {"idle","walk","run","sniff"}:
        raise ValueError("Expected the 30 fps four-action Beagle source from motion/finalize.py.")
    arm.animation_data.action = None
    chains = install(arm, parts, skin)
    endpoints = {}
    for side, chain in chains.items():
        tip_group = parts.vertex_groups[chain[-1]].index
        flap = [parts.matrix_world @ v.co for v in parts.data.vertices
                if any(g.group == tip_group and g.weight > .7 for g in v.groups)]
        endpoints[side] = min(flap, key=lambda point: point.z)
    for track in arm.animation_data.nla_tracks:
        strip = track.strips[0]
        frames, heads = skull_path(arm, track, chains["L"][0], strip.frame_start, strip.frame_end, fps)
        curves = baker._action_curves(strip.action, getattr(strip,"action_slot",None))
        for side, chain in chains.items():
            root = arm.data.bones[chain[0]].head_local
            end = arm.matrix_world.inverted() @ endpoints[side]
            turns = response(heads, root, end, 1 if side=="L" else -1, SAMPLE_RATE, track.name!="sniff")
            for j,name in enumerate(chain):
                key_rotations(curves, arm.pose.bones[name], frames, turns[:,j])
        witnesses = options[track.name].get("witnesses",[])
        options[track.name]["witnesses"] = [w for w in witnesses
            if not (w.get("mesh")==parts.name and w.get("carrier")==arm.pose.bones[chains["L"][0]].parent.name)]
        for side,chain in chains.items():
            options[track.name]["witnesses"].append({"mesh":parts.name,"rest_position":list(endpoints[side]),
                "carrier":arm.pose.bones[chain[0]].parent.name,"min_travel":.001})
    idle = arm.animation_data.nla_tracks["idle"]
    for track in arm.animation_data.nla_tracks:
        track.mute = track != idle
    scene.frame_set(1)
    configure(arm,[parts,skin],idle)
    output.mkdir(parents=True,exist_ok=True)
    export.export({"armature":arm,"parts":parts,"skin":skin},str(output/"beagle.blend"),"blend",animated=True)
    export._select([arm,skin,parts])
    scale = SAMPLE_RATE/fps
    for track in arm.animation_data.nla_tracks:
        track.strips[0].scale = scale
    scene.render.fps = SAMPLE_RATE
    bpy.ops.export_scene.gltf(filepath=str(output/"beagle.glb"),export_format="GLB",use_selection=True,
        export_skins=True,export_all_influences=True,export_animations=True,export_animation_mode="NLA_TRACKS",
        export_yup=True,export_apply=False,export_materials="EXPORT")
    for track in arm.animation_data.nla_tracks:
        track.strips[0].scale = 1
    scene.render.fps = fps
    # The upstream fit/contact data describe geometry and locomotion retained
    # from the exact source. Re-evaluate all poses and geometry-dependent checks.
    retained = ("name","library_version","tip_fits","legs","parts","height","length","clips","contact","root_travel")
    report = {key:base[key] for key in retained}
    report["inherited_fields"] = list(retained)
    report["source_neutral_review"] = base.get("neutral_review")
    report["source_blend_sha256"] = hashlib.sha256(source.read_bytes()).hexdigest()
    here = Path(__file__).resolve()
    dependencies = (here, here.with_name("ear_response.py"), here.parents[1]/"ear_shape.py")
    report["ear_sources_sha256"] = {p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in dependencies}
    report["ear_chains"] = chains
    report["bones"] = len(arm.data.bones)
    for obj in (skin,parts):
        obj.data.calc_loop_triangles()
    report["triangles"] = sum(len(o.data.loop_triangles) for o in (skin,parts))
    report["bind"] = asset_audit.bindings(arm)
    report["files"] = ["beagle.blend","beagle.glb"]
    checks = library_motion.check_baked(arm, base["clips"], options)
    for clip in ("walk","run"):
        checks[clip]["contacts"] = {"status":"measured on reimport","method":"authored planted-paw schedule",
                                    "schedule":options[clip]["stance"]}
    report["checks"] = checks
    report["export_checks"] = asset_audit.check_export(output/"beagle.glb", checks, options)
    (output/"beagle.report.json").write_text(json.dumps(report,separators=(",",":")))
    (output/"expectations.json").write_text(json.dumps(options,indent=2))
    shutil.copyfile(source.with_suffix(".recipe.json"),output/"beagle.recipe.json")
    print("EAR RELEASE",report["export_checks"]["sha256"],report["export_checks"]["status"])


if __name__=="__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("runtime","source","output"):
        parser.add_argument(name,type=Path)
    args = parser.parse_args(sys.argv[sys.argv.index("--")+1:])
    runtime, source, output = (p.resolve() for p in (args.runtime,args.source,args.output))
    if output == source.parent:
        raise ValueError("Choose a new output directory to retain the source scene.")
    here=Path(__file__).resolve().parent
    sys.path[:0]=[str(here),str(here.parent),str(runtime)]
    bpy.ops.wm.open_mainfile(filepath=str(source),load_ui=False)
    build(source,output)
