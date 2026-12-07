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
    arm = tk.armature("rig", {"pivot": ((0, 0, .5), (0, 0, 1.5), None)})
    tk.bind(body, arm, method="distance")
    limit = arm.pose.bones["pivot"].constraints.new("LIMIT_ROTATION")
    limit.owner_space = "LOCAL"
    limit.use_limit_x, limit.min_x, limit.max_x = True, -.2, .2
    tk.ellipsoid("unbound_prop", (0, 2, 0), (.2, .2, .2))
    for name, duration, amp in (("sway", 1.2, .16), ("lift", 2.0, .02)):
        def pose(t, arm):
            tk.clear_pose(arm)
            tk.pose(arm, {"pivot": {"offset": (0, 0, amp * math.sin(2 * math.pi * t))}})
        tk.clip(arm, name, duration, pose)
    # Replacing a track must not produce another clip or leave the old action behind.
    tk.clip(arm, "lift", 2.0, pose)
    assert len(arm.animation_data.nla_tracks) == len(bpy.data.actions) == 2
    bpy.context.scene.frame_set(11)
    tk.pose(arm, {"pivot": {"offset": (.1, 0, 0)}})
    pose_before = arm.pose.bones["pivot"].matrix_basis.copy()
    assert pose_before != Matrix.Identity(4)
    bpy.ops.wm.save_as_mainfile(filepath=str(source))
    result = tk.ship(source.parent / "direct", "control")
    assert result["clips"] == ["sway", "lift"] and result["warnings"]
    assert bpy.context.scene.frame_current == 11 and not limit.mute
    assert arm.pose.bones["pivot"].matrix_basis == pose_before


def check_blend(path):
    import bpy
    from mathutils import Matrix
    bpy.ops.wm.open_mainfile(filepath=str(path), use_scripts=False)
    arm, = [o for o in bpy.context.scene.objects if o.type == "ARMATURE"]
    assert arm.pose.bones["pivot"].matrix_basis == Matrix.Identity(4)
    assert arm.pose.bones["pivot"].constraints[0].mute
    assert not arm.animation_data.action and all(t.mute for t in arm.animation_data.nla_tracks)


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

        report = out / "audit.json"
        audit = ["audit", glb, "--out", report, "--expect-clip", "sway", "--expect-clip", "lift"]
        pf(*audit, "--expect-moving", "sway", "--expect-moving", "lift", "--strict")
        checked = json.loads(report.read_text())
        assert all(c["playback"] == "moving" for c in checked["clips"].values())
        first, second = checked["clips"]["sway"]["sample_frames"][:2]
        assert second - first == 2
        pf(*audit, "--expect-moving", "missing", "--strict", code=4)
        assert json.loads(report.read_text())["missing_motion"] == ["missing"]
        pf(*audit, "--expect-clip", "missing", "--strict", code=4)
        assert json.loads(report.read_text())["missing_clips"] == ["missing"]

        looks = out / "look"
        pf("look", glb, "--clip", "sway", "--frames", 3, "--size", 96, "--out", looks)
        assert all((looks / f"sway_{i:02}.png").is_file() for i in range(3))
    print("toolkit GLB checks passed")


if __name__ == "__main__":
    if "--" not in sys.argv:
        main()
    elif sys.argv[-2] == "fixture":
        fixture()
    else:
        check_blend(sys.argv[-1])
