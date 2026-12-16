"""Regression for a nonzero walk-only FK edit. Run python3 tests/fk_handoff.py."""
import json
from pathlib import Path
import subprocess
import tempfile

from local_handoff import ROOT, pf


def main():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        source = root / "source.json"
        pf("rust", "new", "--template", "quadruped", "--out", source)
        recipe = json.loads(source.read_text())
        recipe["clay"]["voxel"] = 0.017
        recipe["motion"] = {"include": ["idle", "walk"], "wholeBody": True}
        recipe["expectations"] = {"clips": ["idle", "walk"]}
        source.write_text(json.dumps(recipe))
        handoff = root / "handoff"
        pf("rust", "handoff", source, "--out", handoff, "--controls")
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
        assert "bake-controls" in pf("ship", edited, "--exact", "--out", root / "bad", success=False)
        pf("rust", "bake-controls", edited, "--out", baked)
        pf("ship", baked, "--exact", "--out", root / "game")
        original = handoff / "dense/creature.glb"
        result = root / "game/baked.glb"
        report = json.loads(pf("glb", "compare", original, result, success=False))
        assert set(report["differences"]) == {"joint_motion", "joint_basis"}, report
        for check in report["differences"]:
            assert report["checks"][check]["mismatched"] == ["walk"], report


if __name__ == "__main__":
    main()
