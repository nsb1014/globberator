"""Audit an authored rig or an independently imported delivery at the same times."""
import hashlib
from contextlib import ExitStack
import time

import bpy
import numpy as np
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components

from . import baker, deformation, file_format

# Clips that never touch the ground, in scenes saved by the former Blender builder.
OFF_GROUND = ("fly", "glide", "fly_to_glide", "glide_to_fly", "swim", "swim_turn")


def bindings(arm, expected=None, jump=.8):
    """Summarize deform weights on the whole skin and identify discontinuous boundaries."""
    if expected is None:
        rig = baker.rig_of(arm) if file_format.ARMATURE_RIG in arm else {}
        expected = [rig["names"][i] for limb in rig.get("limbs", []) for i in limb["bones"]]
    deform = {bone.name for bone in arm.data.bones if bone.use_deform}
    covered, meshes = set(), {}
    for obj in baker.skinned_meshes(arm):
        groups = {g.index: g.name for g in obj.vertex_groups if g.name in deform}
        weights = [{groups[g.group]: g.weight for g in v.groups if g.group in groups and g.weight > 0}
                   for v in obj.data.vertices]
        for row in weights:
            covered.update(row)
        ids = {name: i for i, name in enumerate(sorted(deform))}
        owners = np.array([ids[max(row, key=row.get)] if row else -1 for row in weights])
        links = np.empty((len(obj.data.edges), 2), dtype=np.int32)
        obj.data.edges.foreach_get("vertices", links.ravel())
        links = links[owners[links[:, 0]] == owners[links[:, 1]]]
        graph = coo_matrix((np.ones(len(links)), links.T), shape=(len(weights), len(weights)))
        _, components = connected_components(graph, directed=False)
        islands = {}
        for name, index in ids.items():
            vertices = np.flatnonzero(owners == index)
            labels, counts = np.unique(components[vertices], return_counts=True)
            if len(labels) > 1:
                islands[name] = [{"witness": int(vertices[np.argmax(components[vertices] == label)]),
                                  "count": int(count)} for label, count in zip(labels, counts)]
        abrupt = []
        for edge in obj.data.edges:
            a, b = edge.vertices
            if any(abs(weights[a].get(k, 0) - weights[b].get(k, 0)) > jump
                   for k in weights[a].keys() | weights[b].keys()):
                abrupt.append([a, b])
        meshes[obj.name] = {"unweighted": [i for i, row in enumerate(weights) if not row],
                            "abrupt_edges": abrupt, "dominant_weight_islands": islands}
    return {"meshes": meshes, "missing_expected": sorted(set(expected) - covered), "weight_jump": jump}


def clip_options(rig, clips):
    grounded = rig.get("locomotion") == "crawl" or any(limb["role"] == "leg" for limb in rig["limbs"])
    return {clip: {"ground": 0.} for clip in clips if (grounded or clip == "crawl")
            and clip not in OFF_GROUND and not clip.startswith("terrain_")}


def inspect_tracks(arm, tracks, options, **sampling):
    from .terrain import Terrain
    resolved = {name: dict(spec) for name, spec in (options or {}).items()}
    terrains = {}
    with ExitStack() as stack:
        for spec in resolved.values():
            path = spec.get("terrain")
            if path:
                if path not in terrains:
                    terrains[path] = Terrain.load(path)
                    stack.callback(terrains[path].remove)
                spec["ground"] = terrains[path].height
        report = deformation.inspect_clips(arm, tracks, expectations=resolved, **sampling)
        for clip, metrics in report.items():
            path = resolved.get(clip, {}).get("terrain")
            if path and "ground" in metrics:
                metrics["ground"]["terrain"] = path
                metrics["ground"]["coverage"] = "rays outside terrain use its minimum height"
        return report


def read_artifact(path, expected=None, options=None, step=None, fps=30, low=.35, high=2., rig_checks=None,
                  min_edge_fraction=.0005, selected=None, strict=False, surface_strain=False):
    """This command owns its Blender scene. Build-local drivers use inspect_clips directly."""
    started = time.monotonic()
    if path.suffix.lower() == ".blend":
        bpy.ops.wm.open_mainfile(filepath=str(path.resolve()), load_ui=False, use_scripts=False)
    elif path.suffix.lower() == ".glb":
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.context.scene.render.fps = fps
        bpy.ops.import_scene.gltf(filepath=str(path.resolve()))
    else:
        raise ValueError("Expected .blend or .glb")
    arms = [obj for obj in bpy.context.scene.objects if obj.type == "ARMATURE"]
    arm = arms[0] if len(arms) == 1 else None
    tracks = list(arm.animation_data.nla_tracks) if arm and arm.animation_data else []
    names = {t.name for t in tracks}
    missing_selected = set(selected or ()) - names
    error = None
    if arm is None:
        error = f"Expected one armature, found {len(arms)}"
    elif missing_selected:
        error = f"Missing selected clips: {sorted(missing_selected)}"
    if error and not strict:
        raise ValueError(error)
    defaults = clip_options(baker.rig_of(arm), names) if arm and file_format.ARMATURE_RIG in arm else {}
    options = {name: {**defaults.get(name, {}), **(options or {}).get(name, {})} for name in names}
    rig_checks = rig_checks or {}
    if selected:
        tracks = [t for t in tracks if t.name in selected]
    clips = inspect_tracks(arm, tracks, options, step=step, low_ratio=low, high_ratio=high,
                           min_edge_fraction=min_edge_fraction, surface_strain=surface_strain) if arm else {}
    with path.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    verified = all(clips.get(t.name, {}).get("playback") in ("moving", "static bound")
                   and not clips[t.name].get("unexpected_motion")
                   and not clips[t.name].get("unbound_meshes") for t in tracks)
    complete = expected is None or names == set(expected)
    return {"artifact": path.name, "sha256": digest, "blender_version": bpy.app.version_string,
            "status": "measured" if verified and complete and not error else "needs review",
            **({"error": error} if error else {}),
            "missing_clips": sorted((set(expected or ()) - names) | missing_selected),
            "unexpected_clips": sorted(names - set(expected)) if expected is not None else [],
            "bind": bindings(arm, rig_checks.get("expected_bones"), rig_checks.get("weight_jump", .8)) if arm else {},
            "controlled_poses": [controlled_pose(arm, spec) for spec in rig_checks.get("bends", ())] if arm else [],
            "clips": clips, "seconds": time.monotonic() - started}


def controlled_pose(arm, spec):
    """Compare user-defined world-space sections at neutral and at one isolated local bend."""
    from mathutils import Matrix, Quaternion
    from .asset_validation import measure_evaluated_sections

    animation = arm.animation_data
    pose = arm.data.pose_position
    matrices = {b.name: b.matrix_basis.copy() for b in arm.pose.bones}
    action = animation.action if animation else None
    slot = getattr(animation, "action_slot", None)
    use_nla = animation.use_nla if animation else False
    objects = baker.skinned_meshes(arm)
    try:
        if animation:
            animation.action = None
            animation.use_nla = False
        arm.data.pose_position = "POSE"
        for bone in arm.pose.bones:
            bone.matrix_basis = Matrix.Identity(4)
        bpy.context.view_layer.update()
        sections = spec["sections"]
        rest = measure_evaluated_sections(objects, sections)
        arm.pose.bones[spec["bone"]].matrix_basis = Quaternion(
            spec["axis"], np.deg2rad(spec["degrees"])).to_matrix().to_4x4()
        bpy.context.view_layer.update()
        return {"spec": spec, "rest": rest, "bent": measure_evaluated_sections(objects, sections)}
    finally:
        for bone in arm.pose.bones:
            bone.matrix_basis = matrices[bone.name]
        arm.data.pose_position = pose
        if animation:
            animation.use_nla = use_nla
            animation.action = action
            if slot:
                animation.action_slot = slot
        bpy.context.view_layer.update()
