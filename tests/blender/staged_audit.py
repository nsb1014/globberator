"""Run with Blender -P or packaged bpy. Exercise authored and reimported geometry."""
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

import bpy
import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from globberator import asset_audit, baker, builder, catalog, deformation, export, pose_probes
from globberator.findings import discontinuities, strain_episodes


def grouping():
    points = np.arange(18).reshape(-1, 3)
    edges = np.array([[0, 1], [1, 2], [3, 4]])
    hit = edges, np.array([.1, .2, .15])
    clear = edges[:0], hit[1][:0]
    groups = strain_episodes([hit, hit, clear, hit], [1, 2, 3, 4], points)
    assert len(groups) == 4
    assert sum(len(row["edges"]) for group in groups for row in group["hits"]) == 9
    motion = np.array([0, 1, 2, 12, 13])[:, None, None]
    assert [h["frames"] for h in discontinuities(motion, [0,1,2,3,4], 30, floor=.1)] == [[2,3]]
    assert not discontinuities(motion, [0,1,2,12,13], 30, floor=.1)
    spike = np.array([0,0,0,10,0,0,0])[:, None, None]
    assert len(discontinuities(spike, list(range(7)), 30, floor=.1)) == 2


def fixture():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.object.armature_add()
    arm = bpy.context.object
    bone = arm.pose.bones[0]
    bpy.ops.mesh.primitive_cube_add(size=.2, location=(0, 0, .05))
    skin = bpy.context.object
    skin.parent = arm
    mod = skin.modifiers.new("skin", "ARMATURE")
    mod.object = arm
    skin.vertex_groups.new(name=bone.name).add(range(8), 1., "REPLACE")
    ad = arm.animation_data_create()
    for name in ("feeding", "idle"):
        action = bpy.data.actions.new(name)
        if hasattr(action, "slots"):
            action.slots.new("OBJECT", "Unused")
            slot = action.slots.new("OBJECT", arm.name)
        ad.action = action
        if hasattr(action, "slots"):
            ad.action_slot = slot
        for frame, height in ((1, 0), (3, .4 if name == "feeding" else 0), (5, 0)):
            bone.location.x = height
            bone.keyframe_insert("location", frame=frame)
        track = ad.nla_tracks.new()
        track.name = name
        strip = track.strips.new(name, 1, action)
        if hasattr(strip, "action_slot"):
            strip.action_slot = slot
        track.mute = True
        ad.action = None
    return arm, skin


def playback(directory):
    arm, skin = fixture()
    tracks = list(arm.animation_data.nla_tracks)
    options = {"idle": {"static": True, "ground": 0}, "feeding": {"ground": 0, "witnesses": [
        {"mesh": skin.name, "rest_position": [0,0,0], "carrier": arm.pose.bones[0].name, "max_drift": .001},
        {"bone": arm.pose.bones[0].name, "max_drift": .001}]}}
    report = deformation.inspect_clips(arm, tracks, expectations=options)
    assert report["idle"]["playback"] == "static bound"
    assert all(row["ground"]["hits"] for row in report.values())
    assert report["feeding"]["witnesses"][0]["status"] == "measured"
    assert deformation.inspect_clips(arm, [arm.animation_data.nla_tracks["idle"]])["idle"]["playback"].startswith("frozen")
    healthy = asset_audit.bindings(arm, [arm.pose.bones[0].name])
    assert not healthy["missing_expected"] and not healthy["meshes"][skin.name]["unweighted"]
    skin.vertex_groups[0].remove([0])
    failing = asset_audit.bindings(arm, ["missing"])
    assert failing["missing_expected"] == ["missing"] and failing["meshes"][skin.name]["unweighted"] == [0]
    skin.vertex_groups[0].add([0], 1, "REPLACE")
    pose = asset_audit.controlled_pose(arm, {"bone": arm.pose.bones[0].name, "axis": [1,0,0],
        "degrees": 15, "sections": {"shaft": {"origin": [0,0,.05], "normal": [0,0,1], "direction": [1,0,0]}}})
    assert pose["rest"]["shaft"]["area"] > 0 and pose["bent"]["shaft"]["area"] > 0
    assert report["feeding"]["witnesses"][1]["status"] == "review"
    glb = directory / "motion.glb"
    export.export({"armature": arm, "skin": skin, "parts": None}, str(glb), "glb")
    checked = asset_audit.read_artifact(glb, ["idle","feeding"], options, step=.5, fps=24)
    assert not checked["missing_clips"] and not checked["unexpected_clips"]
    assert checked["clips"]["feeding"]["surface_excursion"] > .35
    assert checked["clips"]["idle"]["playback"] == "static bound"
    arm, = (o for o in bpy.context.scene.objects if o.type == "ARMATURE")
    ad = arm.animation_data
    track = ad.nla_tracks["feeding"]
    if hasattr(track.strips[0], "action_slot"):
        # Reproduce the old direct-action probe with a deliberately wrong slot.
        strip = track.strips[0]
        valid = strip.action_slot
        bad = strip.action.slots.new("OBJECT", "No motion")
        ad.use_nla = False
        ad.action = strip.action
        ad.action_slot = bad
        bpy.context.scene.frame_set(1)
        p = arm.pose.bones[0].head.copy()
        bpy.context.scene.frame_set(3)
        assert (arm.pose.bones[0].head - p).length < 1e-6
        ad.action = None
        ad.use_nla = True
        strip.action_slot = bad
        report = deformation.inspect_clips(arm, [track])
        assert report["feeding"]["playback"] == "invalid binding"
        assert "ground" not in report["feeding"]
        strip.action_slot = valid
    else:
        track.strips[0].mute = True
        assert pose_probes.binding_problem(arm, track)


def shell_count(obj):
    mesh = obj.data
    edges = np.empty((len(mesh.edges), 2), dtype=np.int32)
    mesh.edges.foreach_get("vertices", edges.ravel())
    return len(list(deformation._shells(obj, mesh, edges, 0)))


def quads(name, verts, faces, groups=None):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.collection.objects.link(obj)
    for group, indices in (groups or {"Spine": range(len(verts))}).items():
        obj.vertex_groups.new(name=group).add(list(indices), 1., "REPLACE")
    return obj


def seams(directory):
    """Split seam vertices weld into one shell; touching or stacked surfaces stay apart."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    grid = []
    for i in range(24):
        for j in range(24):
            x, y = i * .05, j * .05
            grid += [(x, y, 0), (x + .05, y, 0), (x + .05, y + .05, 0), (x, y + .05, 0)]
    assert shell_count(quads("grid", grid, [tuple(range(k, k + 4)) for k in range(0, len(grid), 4)])) == 1
    pair = [(0,0,0), (1,0,0), (1,1,0), (0,1,0), (1,0,0), (2,0,0), (2,1,0), (1,1,0)]
    assert shell_count(quads("split", pair, [(0,1,2,3), (4,5,6,7)])) == 1
    assert shell_count(quads("independent", pair, [(0,1,2,3), (4,5,6,7)],
                             {"a": range(4), "b": range(4, 8)})) == 2
    point = [(0,0,0), (1,0,0), (0,1,0), (1,0,0), (2,0,0), (2,1,0)]
    assert shell_count(quads("point", point, [(0,1,2), (3,4,5)])) == 2
    stacked = [(0,0,0), (1,0,0), (1,1,0), (0,1,0), (0,0,0), (0,1,0), (1,1,0), (1,0,0)]
    assert shell_count(quads("stacked", stacked, [(0,1,2,3), (4,5,6,7)])) == 2

    # A flat-shaded sphere with per-face UVs comes back from glTF split at every face.
    arm, skin = fixture()
    bpy.data.objects.remove(skin)
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=2, radius=.1, location=(0, 0, .05))
    skin = bpy.context.object
    skin.data.uv_layers.new()
    for index, loop in enumerate(skin.data.uv_layers[0].data):
        loop.uv = (index * .001, 0)
    skin.parent = arm
    skin.modifiers.new("skin", "ARMATURE").object = arm
    skin.vertex_groups.new(name=arm.pose.bones[0].name).add(range(len(skin.data.vertices)), 1., "REPLACE")
    source_vertices = len(skin.data.vertices)
    glb = directory / "seams.glb"
    export.export({"armature": arm, "skin": skin, "parts": None}, str(glb), "glb")
    before = {o.name for o in bpy.data.objects}
    bpy.ops.import_scene.gltf(filepath=str(glb))
    # The importer also adds an unskinned icosphere as the bones' display shape.
    rig, = (o for o in bpy.data.objects if o.name not in before and o.type == "ARMATURE")
    imported, = baker.skinned_meshes(rig)
    assert len(imported.data.vertices) > source_vertices
    assert shell_count(imported) == 1


def bindings_and_frozen():
    """Unbound or disabled skins and frozen clips are flagged, declared static holds are not."""
    arm, skin = fixture()
    tracks = list(arm.animation_data.nla_tracks)
    idle = [arm.animation_data.nla_tracks["idle"]]
    assert deformation.flagged_clips(deformation.inspect_clips(arm, idle)) == ["idle"]
    held = deformation.inspect_clips(arm, idle, expectations={"idle": {"static": True}})
    assert held["idle"]["static"] and not deformation.flagged_clips(held)

    extra = skin.copy()
    extra.data = skin.data.copy()
    extra.modifiers.clear()
    bpy.context.collection.objects.link(extra)
    report = deformation.inspect_clips(arm, tracks)
    assert all(row["unbound_meshes"] == [extra.name] for row in report.values())
    assert sorted(deformation.flagged_clips(report)) == ["feeding", "idle"]
    bpy.data.objects.remove(extra)
    stray = skin.copy()
    stray.data = skin.data.copy()
    stray.modifiers.clear()
    stray.parent = None
    bpy.context.collection.objects.link(stray)
    assert not any("unbound_meshes" in row for row in deformation.inspect_clips(arm, tracks).values())
    bpy.data.objects.remove(stray)

    skin.modifiers[0].show_viewport = False
    report = deformation.inspect_clips(arm, tracks)
    assert {row["playback"] for row in report.values()} == {"missing_armature_modifier"}
    assert sorted(deformation.flagged_clips(report)) == ["feeding", "idle"]


def intersections():
    points = [np.array([(0,0,0), (2,0,0), (0,2,0), (.5,.5,-1), (.5,.5,1), (.5,2,0)])]
    shells = [("hide", 0, np.arange(6), [[0,1,2], [3,4,5], [0,2,5]])]
    pairs = pose_probes.intersection_pairs(shells, points)
    assert ("hide",0,1) in pairs and ("hide",0,2) not in pairs


def tip_fit():
    from mathutils import Matrix
    part = catalog.get("foot_hoof")
    points = builder.part_points(part, part.defaults(), seated=True)
    common = part, points, Matrix.Identity(3), 1., .1, 1.
    value = builder.measure_tip(*common, {})["dimensions"]["length/limb length"]
    assert not builder.measure_tip(*common, {"length/limb length": [value, value]})["warnings"]
    assert builder.measure_tip(*common, {"length/limb length": [0, .1 * value]})["warnings"]


if __name__ == "__main__":
    tip_fit()
    grouping()
    intersections()
    bindings_and_frozen()
    with TemporaryDirectory() as tmp:
        playback(Path(tmp))
        seams(Path(tmp))
    print("Staged audit fixtures passed")
