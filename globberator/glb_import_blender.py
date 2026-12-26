"""Open a skinned GLB as an editable Blender scene, as close to lossless as possible.

Requires Blender (`bpy`). The steps and the reasons for each import setting are
in docs/glb-import.md. `import_and_verify` checks the rig against another GLB of it when
one is given, imports the file, saves the scene, then proves an untouched round trip by
exporting it with `toolkit.ship(exact=True)` and comparing the result with the
source. It never edits the source files.
"""
import os
from pathlib import Path

import bpy
import numpy as np

from . import glb_compare
from .glb import Glb

IMPORT_SETTINGS = dict(merge_vertices=False, import_shading="NORMALS", bone_heuristic="BLENDER",
                       guess_original_bind_pose=False)


def _single(items, what):
    if len(items) != 1:
        raise ValueError("expected one %s in the GLB, found %d" % (what, len(items)))
    return items[0]


def import_file(src_path, fps=30):
    """Import a skinned GLB into a fresh scene. Returns the armature and mesh objects."""
    source = Glb(src_path)
    # Blender 5 expanded action names, but the matching NLA track still
    # holds only 63 UTF-8 bytes. Exact export requires identical names.
    limit = 63
    for index, name in enumerate(source.animations()):
        size = len(name.encode("utf-8"))
        if size > limit:
            raise ValueError(f"Animation {index} name uses {size} UTF-8 bytes. "
                             f"Shorten it to at most {limit} bytes for NLA tracks in Blender {bpy.app.version_string}.")
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.fps, scene.render.fps_base = int(fps), 1.0
    status = bpy.ops.import_scene.gltf(filepath=os.path.abspath(src_path), **IMPORT_SETTINGS)
    if "FINISHED" not in status:
        raise RuntimeError("Blender could not import " + str(src_path))
    arm = _single([o for o in scene.objects if o.type == "ARMATURE"], "armature")
    mesh = _single([o for o in scene.objects if o.type == "MESH"
                    and any(m.type == "ARMATURE" and m.object == arm for m in o.modifiers)], "skinned mesh")

    # Vertex order is kept with merging off; check it before writing per-vertex data back.
    prim = source.primitive(_single(source.skinned_meshes(), "skinned mesh")[1])
    co = np.empty(len(mesh.data.vertices) * 3)
    mesh.data.vertices.foreach_get("co", co)
    co = co.reshape(-1, 3)
    expected = prim["POSITION"][:, [0, 2, 1]] * [1, -1, 1]      # glTF Y-up -> Blender Z-up
    if len(co) != len(expected) or np.abs(co - expected).max() > 1e-6:
        raise RuntimeError("the importer changed the vertex order; cannot safely restore per-vertex colours or normals. Use the dense editable handoff where possible.")

    # The importer stores COLOR_0 as 8-bit colour per face corner; restore exact float colour per vertex.
    if "COLOR_0" in prim:
        colors = mesh.data.color_attributes
        old = colors.active_color or (colors[0] if len(colors) else None)
        name = old.name if old else "Color"
        if old is not None:
            colors.remove(old)
        new = colors.new(name, "FLOAT_COLOR", "POINT")
        rgba = np.ones((len(co), 4))
        rgba[:, :prim["COLOR_0"].shape[1]] = prim["COLOR_0"]
        new.data.foreach_set("color", rgba.ravel())
        colors.active_color = new
        colors.render_color_index = colors.find(name)

    normals = _restore_normals(mesh.data, prim) if "NORMAL" in prim else "none"

    # Exact export names clips by action: give each track's action the track's
    # name (Blender 4.2 imports "walk" as action "walk_<mesh>").
    ad = arm.animation_data
    for track in (ad.nla_tracks if ad else []):
        for strip in track.strips:
            if strip.action is not None and strip.action.name != track.name:
                strip.action.name = track.name
    # The importer drops animation extras; keep each clip's metadata on its action.
    for clip_name, clip in source.animations().items():
        action = bpy.data.actions.get(clip_name)
        if action is None:
            raise RuntimeError("clip %s did not import as an action" % clip_name)
        extras = clip.get("extras", {}).get("globberator")
        if extras is not None:
            action["globberator"] = extras
    tracks = {t.name: t for t in ad.nla_tracks} if ad else {}
    missing = sorted(set(source.animations()) - set(tracks))
    if missing:
        raise RuntimeError("clips without an NLA track after import: " + ", ".join(missing))

    if ad:
        ad.action = None
    for pb in arm.pose.bones:
        pb.matrix_basis.identity()
    scene.frame_set(scene.frame_start)
    return arm, mesh, normals


def _restore_normals(me, prim):
    """Store the source normals exactly where Blender can (5.0+); otherwise keep the importer's.

    Blender 5 accepts a float `custom_normal` attribute per vertex. It keeps the
    normals to float precision and, because no corner normals differ, the exporter
    splits no vertices. Earlier versions store custom normals compressed per
    corner (about 0.2 degrees), and the exporter splits vertices on edges shared by
    more than two triangles. Returns which storage is used.
    """
    if bpy.app.version < (5, 0, 0):
        return "compressed_corner"
    normals = prim["NORMAL"][:, [0, 2, 1]] * [1, -1, 1]
    if "custom_normal" in me.attributes:
        me.attributes.remove(me.attributes["custom_normal"])
    attr = me.attributes.new("custom_normal", "FLOAT_VECTOR", "POINT")
    attr.data.foreach_set("vector", normals.ravel())
    if me.normals_domain != "POINT" or not me.has_custom_normals:
        raise RuntimeError("Blender %s did not accept float custom normals" % bpy.app.version_string)
    return "float_point"


def import_and_verify(src_path, rig_path, out_dir, name, fps=30, *, rig_sha256=None):
    """Rig check, import, save `name.blend`, then the untouched round trip. Returns the report."""
    from . import toolkit
    out = Path(out_dir)
    report = {"format": "globberator.glb-import", "version": 1, "blender": bpy.app.version_string,
              "import_settings": IMPORT_SETTINGS, "fps": int(fps)}
    # Hash the exact bytes of the loaded reference when a delivery was selected,
    # not a second read that may differ from what the rig comparison consumes.
    reference = Glb(rig_path, expected_sha256=rig_sha256) if rig_sha256 is not None else rig_path
    report["rig_check"] = glb_compare.rig_check(reference, src_path) if rig_path else None
    if report["rig_check"] is not None and not report["rig_check"]["ok"]:
        report["ok"] = False
        report["stopped"] = "the GLB does not match the rig it was checked against: " + ", ".join(report["rig_check"]["differences"])
        return report
    _, _, normals = import_file(src_path, fps)
    blend = out / (name + ".blend")
    bpy.ops.wm.save_as_mainfile(filepath=str(blend))
    shipped = toolkit.ship(str(out / "roundtrip"), name, formats=("glb",), exact=True)
    report["blend"] = blend.name
    report["normals"] = normals
    report["ship_warnings"] = shipped["warnings"]
    report["round_trip"] = glb_compare.compare(src_path, shipped["paths"][0], **tolerances(normals))
    report["ok"] = report["round_trip"]["ok"]
    if not report["ok"]:
        report["stopped"] = "the untouched round trip changed: " + ", ".join(report["round_trip"]["differences"])
        match = report["round_trip"]["checks"].get("vertex_match", {})
        if not match.get("ok", True):
            report["stopped"] += "; " + match["reason"]
    return report


def tolerances(normals):
    """Comparison settings for a re-export of a scene imported with `normals` storage."""
    from .glb_import import comparison_profile
    profile = comparison_profile(normals)
    return dict(allow_splits=profile["allow_splits"], tolerance=dict(normal=profile["normal_tolerance"]))
