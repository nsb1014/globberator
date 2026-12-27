"""Regression for a nonzero walk-only FK edit. Run python3 tests/fk_handoff.py."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import numpy as np

from local_handoff import ROOT, run_blender_tools

sys.path.insert(0, str(ROOT))
from globberator.glb import Glb


def check_walk(original, result):
    a, b = Glb(original), Glb(result)
    paw = "fore_paw_L"
    names, parents, _ = a.skin()
    c, s = np.cos(0.27), np.sin(0.27)
    offset = np.array([[1, 0, 0, 0], [0, c, -s, 0], [0, s, c, 0], [0, 0, 0, 1]])
    for phase in np.linspace(0, 1, 25):
        poses = []
        for glb in (a, b):
            clip = glb.animations()["walk"]
            start, end = glb.time_range(clip)
            poses.append(glb.world_pose(clip, start + phase * (end - start)))
        before, after = poses
        if phase == 0.5:
            np.testing.assert_allclose(after[paw], before[paw] @ offset, atol=1e-5, rtol=0)
        for name in names:
            ancestor = name
            while ancestor is not None and ancestor != paw:
                ancestor = parents[ancestor]
            if ancestor is None:
                np.testing.assert_allclose(after[name], before[name], atol=1e-5, rtol=0,
                                           err_msg=f"{name} moved at phase {phase}")


def ship(scene, output, *, success=True):
    result = subprocess.run(
        ["blender", "-b", "--python-exit-code", "1", "-P", ROOT / "blender_tools.py",
         "--", "ship", scene, "--exact", "--out", output],
        cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    assert (result.returncode == 0) == success, result.stdout
    return result.stdout


def main():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        source = root / "source.json"
        recipe = json.loads((ROOT / "rust/crates/gb-tools/tests/fixtures/bodies/walker.json").read_text())
        recipe["clay"]["voxel"] = 0.017
        recipe["motion"] = {"include": ["idle", "walk"], "clips": {
            "idle": {"length": 1, "tracks": {}, "ground": False},
            "walk": {"length": 1, "loop": True, "ground": False, "tracks": {
                "bone:fore_paw_L.rotation": [[0,0,0,0], [0.5,8,0,0], [1,0,0,0]]}}}}
        recipe["expectations"] = {"clips": ["idle", "walk"]}
        source.write_text(json.dumps(recipe))
        handoff = root / "handoff"
        run_blender_tools("handoff", source, "--out", handoff, "--controls")
        subprocess.run(["blender", "-b", "--python-exit-code", "1", "-P", ROOT / "tests/clip_switch.py",
                        "--", handoff / "edit/creature.blend"], check=True)
        edited, baked = root / "edited.blend", root / "baked.blend"
        script = root / "edit.py"
        script.write_text('''
import bpy
from mathutils import Quaternion
arm, = [o for o in bpy.context.scene.objects if o.type == "ARMATURE"]
ad = arm.animation_data
action = ad.nla_tracks["walk"].strips[0].action
ad.action = action
fk = arm.pose.bones["FK_fore_paw_L"]
start, end = action.frame_range
for time, angle in [(start, 0), ((start + end)/2, 0.27), (end, 0)]:
    fk.rotation_quaternion = Quaternion((1, 0, 0), angle)
    fk.keyframe_insert(data_path="rotation_quaternion", frame=time)
ad.action = None
bpy.ops.wm.save_as_mainfile(filepath=%r)
''' % str(edited))
        subprocess.run(["blender", "-b", handoff / "controls.blend", "--python-exit-code", "1",
                        "-P", script], cwd=ROOT, check=True)
        assert "bake-controls" in ship(edited, root / "bad", success=False)
        run_blender_tools("bake-controls", edited, "--out", baked)
        ship(baked, root / "game")
        original = handoff / "dense/creature.glb"
        result = root / "game/baked.glb"
        check_walk(original, result)
        report = json.loads(run_blender_tools("glb", "compare", original, result, success=False))
        assert set(report["differences"]) == {"joint_motion", "joint_basis"}, report
        for check in report["differences"]:
            assert report["checks"][check]["mismatched"] == ["walk"], report


if __name__ == "__main__":
    main()
