"""Optional authoring toolkit, played from a clean GLB import.

Run from the checkout: python3 tests/blender/toolkit_glb.py
"""
import hashlib
import json
import math
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def fixture():
    import bpy
    from mathutils import Matrix
    sys.path.insert(0, str(ROOT))
    from globberator import toolkit as tk

    source = Path(sys.argv[-1])
    bpy.ops.wm.read_factory_settings(use_empty=True)
    body = tk.fuse([tk.ellipsoid("front_volume", (0, -.3, 1), (.5, .65, .5)),
                    tk.ellipsoid("back_volume", (0, .3, 1), (.48, .7, .46))], voxel=.1)
    arm = tk.armature("rig", {
        "control": ((0, 0, 0), (0, 0, .5), None, False),
        "pivot": ((0, 0, .5), (0, 0, 1.5), "control"),
        "tip": ((0, 0, 1.5), (0, 0, 2), "pivot"),
    })
    arm.pose.bones["pivot"].rotation_mode = "XYZ"
    arm.pose.bones["tip"].rotation_mode = "AXIS_ANGLE"
    tk.bind(body, arm, method="distance")
    limit = arm.pose.bones["pivot"].constraints.new("LIMIT_ROTATION")
    limit.owner_space = "LOCAL"
    limit.use_limit_x, limit.min_x, limit.max_x = True, -.2, .2
    tk.ellipsoid("unbound_prop", (0, 2, 0), (.2, .2, .2))
    cube = tk.ellipsoid("fallback_probe", (0, 0, 4), (.02, .02, .02))
    weights = tk.bind(cube, arm, method="envelope", exclude=("tip",), smooth=0)
    assert weights["fallback_vertices"] == len(cube.data.vertices)
    assert "tip" not in weights["dominant_vertices"]
    bpy.data.objects.remove(cube, do_unlink=True)
    for name, duration, amp in (("sway", 1.2, .16), ("lift", 2.0, .02)):
        def pose(t, arm):
            tk.clear_pose(arm)
            wave = math.sin(2 * math.pi * t)
            arm.pose.bones["control"].location.x = amp * wave
            arm.pose.bones["pivot"].rotation_euler.x = amp * wave
            arm.pose.bones["tip"].rotation_axis_angle = (2 * amp * wave, 1, 0, 0)
        tk.clip(arm, name, duration, pose)
    try:
        tk.clip(arm, "wrong_rate", 1, pose, fps=24)
    except ValueError as exc:
        assert "fps" in str(exc)
    else:
        raise AssertionError("a conflicting sample rate changed the scene clock")
    assert bpy.context.scene.render.fps == 30
    # Replacing a track must not produce another clip or leave the old action behind.
    tk.clip(arm, "lift", 2.0, pose)
    assert len(arm.animation_data.nla_tracks) == len(bpy.data.actions) == 2
    bpy.context.scene.frame_set(11)
    arm.pose.bones["pivot"].rotation_euler.x = .1
    bpy.context.view_layer.update()
    pose_before = arm.pose.bones["pivot"].matrix_basis.copy()
    assert pose_before != Matrix.Identity(4)
    bpy.ops.wm.save_as_mainfile(filepath=str(source))
    result = tk.ship(source.parent / "direct", "control")
    assert result["clips"] == ["sway", "lift"] and result["warnings"]
    assert bpy.context.scene.frame_current == 11 and not limit.mute
    assert arm.pose.bones["pivot"].matrix_basis == pose_before

    track = arm.animation_data.nla_tracks["sway"]
    first = track.strips[0]
    first.scale = 2
    second = track.strips.new("repeat", int(first.frame_end) + 1, first.action)
    assert abs(tk._clip_seconds(arm, "sway") - (second.frame_end - first.frame_start) / 30) < 1e-5
    for frame in (first.frame_start + 18, second.frame_start + 9):
        tk._pose_clip(arm, "sway", (frame - first.frame_start) / 30)
        assert abs(arm.pose.bones["control"].location.x - .16) < 1e-5


def check_blend(path):
    import bpy
    from mathutils import Matrix
    bpy.ops.wm.open_mainfile(filepath=str(path), use_scripts=False)
    arm, = [o for o in bpy.context.scene.objects if o.type == "ARMATURE"]
    assert arm.pose.bones["pivot"].matrix_basis == Matrix.Identity(4)
    assert arm.pose.bones["pivot"].constraints[0].mute
    assert not arm.animation_data.action and all(t.mute for t in arm.animation_data.nla_tracks)


def check_motion(path):
    import bpy
    from mathutils import Vector
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.fps = 30
    bpy.ops.import_scene.gltf(filepath=str(path))
    arm, = [o for o in scene.objects if o.type == "ARMATURE"]
    ad = arm.animation_data
    ad.action = None
    for track in ad.nla_tracks:
        track.mute = track.name != "sway"
    strip = ad.nla_tracks["sway"].strips[0]
    scene.frame_set(int(strip.frame_start))
    def points():
        return [arm.matrix_world @ point for point in
                (arm.pose.bones["pivot"].head, arm.pose.bones["pivot"].tail, arm.pose.bones["tip"].tail)]
    rest = points()
    scene.frame_set(int(strip.frame_start) + 9)
    head, pivot, tip = points()
    assert (head - rest[0] - Vector((.16, 0, 0))).length < .001, (head, rest[0])
    assert abs((pivot - head).angle(rest[1] - rest[0]) - .16) < .001
    assert abs((tip - pivot).angle(rest[2] - rest[1]) - .48) < .001


def read_glb(path):
    data = path.read_bytes()
    n, = struct.unpack_from("<I", data, 12)
    return json.loads(data[20:20+n])


def main():
    launcher = ["blender", "-b", "-t", "2", "--python-exit-code", "1"]
    def run(*args, code=0):
        r = subprocess.run([*launcher, *map(str, args)], text=True,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=150)
        assert r.returncode == code, r.stdout
        return r.stdout

    def pf(*args, code=0):
        return run("-P", ROOT / "pf.py", "--", *args, code=code)

    with tempfile.TemporaryDirectory() as tmp:
        workspace = Path(tmp) / "workspace"
        workspace.mkdir()
        pf("workspace", "init", "--workspace", workspace)
        pf("project", "new", "fixture", "--workspace", workspace)
        project = workspace / "projects/fixture"
        source = project / "work/src/author.py"
        source.write_text("# editable source used to exercise workspace handoff\n")
        scene = project / "scratch/source.blend"
        out = project / "scratch/export"
        run("-P", __file__, "--", "fixture", scene)
        original = hashlib.sha256(scene.read_bytes()).hexdigest()
        assert "must not overwrite" in pf("ship", scene, "--out", scene.parent, code=1)
        assert "unbound_prop" in pf("ship", scene, "--out", out, "--source", source)
        assert hashlib.sha256(scene.read_bytes()).hexdigest() == original
        run("-P", __file__, "--", "check", out / "source.blend")
        glb = out / "source.glb"
        run("-P", __file__, "--", "motion", glb)
        gltf = read_glb(glb)
        assert len(gltf["meshes"]) == 1 and len(gltf["skins"]) == 1
        assert "unbound_prop" not in {n.get("name") for n in gltf["nodes"]}
        clips = {a["name"]: a for a in gltf["animations"]}
        assert set(clips) == {"sway", "lift"}
        for name, length in (("sway", 1.2), ("lift", 2.0)):
            times = [gltf["accessors"][s["input"]] for s in clips[name]["samplers"]]
            assert abs(min(t["min"][0] for t in times)) < 1e-5
            assert abs(max(t["max"][0] for t in times) - length) < 1e-5

        rec = json.loads((out / "source.provenance.json").read_text())
        assert rec["input_scene_sha256"] == original and rec["authoring_source"] == "work/src/author.py"
        assert {"source.glb", "source.blend"} == set(rec["outputs"])
        pf("project", "save", "fixture", "delivery", "--workspace", workspace,
           "--deliverable", "scratch/export/source.glb")
        saved = project / "saved/delivery"
        assert (saved / "work/src/author.py").is_file()
        pf("project", "verify", saved)
        assert (saved / "scratch/export/source.provenance.json").is_file()
        assert rec["output_sha256"][glb.name] == hashlib.sha256(glb.read_bytes()).hexdigest()

        report = out / "audit.json"
        audit = ["audit", glb, "--out", report, "--expect-clip", "sway", "--expect-clip", "lift"]
        pf(*audit, "--surface-strain", "--expect-moving", "sway", "--expect-moving", "lift", "--strict")
        checked = json.loads(report.read_text())
        assert all(c["playback"] == "moving" for c in checked["clips"].values())
        for clip in checked["clips"].values():
            assert clip["surface_strain"]
            assert all(m["measured_triangles"] > 0 for m in clip["surface_strain"].values())
        first, second = checked["clips"]["sway"]["sample_frames"][:2]
        assert second - first == 2
        pf(*audit, "--expect-moving", "missing", "--strict", code=4)
        assert json.loads(report.read_text())["missing_motion"] == ["missing"]
        pf(*audit, "--expect-clip", "missing", "--strict", code=4)
        assert json.loads(report.read_text())["missing_clips"] == ["missing"]

        pf("audit", glb, "--out", report, "--clip", "absent", "--strict", code=4)
        missing = json.loads(report.read_text())
        assert missing["missing_clips"] == ["absent"] and missing["sha256"] == rec["output_sha256"][glb.name]
        mesh_only = out / "mesh.glb"
        run("--python-expr", "import bpy; bpy.ops.export_scene.gltf(filepath=" + repr(str(mesh_only)) + ")")
        pf("audit", mesh_only, "--out", report, "--strict", code=4)
        assert "armature" in json.loads(report.read_text())["error"]

        looks = out / "look"
        pf("look", glb, "--views", "front", "--size", 96, "--out", looks)
        pf("look", glb, "--clip", "sway", "--frames", 3, "--size", 96, "--ref", looks / "front.png", "--out", looks)
        assert all((looks / f"sway_{i:02}.png").is_file() for i in range(3))
        sheet = (looks / "sway_sheet.png").read_bytes()
        assert struct.unpack_from(">II", sheet, 16) == (4 * 480, 360)

        replacement = project / "scratch/changed.blend"
        run(str(scene), "--python-expr",
            "import bpy; bpy.data.objects['rig'].location.x += 1; bpy.ops.wm.save_as_mainfile(filepath="
            + repr(str(replacement)) + ")")
        pf("ship", replacement, "--name", "source", "--out", out, "--formats", "glb")
        record_path = out / "source.provenance.json"
        remaining = json.loads(record_path.read_text())
        assert remaining["outputs"] == ["source.blend"]
        assert set(remaining["output_sha256"]) == {"source.blend"}
        # An independently restored old record must also fail the output-digest check.
        record_path.write_text(json.dumps(rec))
        assert hashlib.sha256(glb.read_bytes()).hexdigest() != rec["output_sha256"][glb.name]
        pf("project", "save", "fixture", "replacement", "--workspace", workspace,
           "--deliverable", "scratch/export/source.glb")
        assert not (project / "saved/replacement/scratch/export/source.provenance.json").exists()
    print("toolkit GLB checks passed")


if __name__ == "__main__":
    if "--" not in sys.argv:
        main()
    elif sys.argv[-2] == "fixture":
        fixture()
    elif sys.argv[-2] == "motion":
        check_motion(sys.argv[-1])
    else:
        check_blend(sys.argv[-1])
