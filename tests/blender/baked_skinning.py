"""Rebake the repaired joints and check edge lengths on the imported GLBs.

blender -b -t 2 --python-exit-code 1 -P tests/blender/baked_skinning.py
"""
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from globberator import asset_audit, baker, export
from globberator.cli import build, reset
from tests import rigs
from tests.blender.application_motion import attach


def run(directory):
    hand = attach(rigs.humanoid(), "mouth_jaws", u=.97, theta=-90)
    insect = attach(rigs.legged(3), "wing_bat", u=.65, theta=60)
    glider = attach(dict(rigs.quadruped(), locomotion="flight"), "multianchor_glide_membrane")
    for name, recipe, clip, lower, upper in (
        ("horse", rigs.quadruped(), "run", .50, 2.),
        ("hand", hand, "grasp", .35, 2.),
        ("insect", insect, "run", .99, 1.01),
        ("glider", glider, "scan", .35, 2.),
        ("bat", rigs.metaball_flyer(), "glide", .35, 2.),
        ("bell", attach(rigs.legless(), "bell_radial"), "rim_retract", .35, 2.),
    ):
        reset()
        result = build(recipe, "preview")
        baker.bake_all(result["armature"], clips=[clip])
        path = directory / f"{name}.glb"
        export.export(result, str(path), "glb")
        step = .5 if name == "insect" else None
        measurement = asset_audit.read_artifact(path, selected=[clip], step=step)["clips"][clip]
        if name in ("insect", "glider"):
            assert not measurement["new_shell_contacts"], (name, clip, measurement["new_shell_contacts"])
        assert measurement["playback"] == "moving", (name, clip)
        ratios = measurement["min_edge_ratio"], measurement["max_edge_ratio"]
        assert lower <= ratios[0] <= ratios[1] <= upper, (name, clip, ratios)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        run(Path(directory))
