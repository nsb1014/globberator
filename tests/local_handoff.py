"""Integration test. Run python3 tests/local_handoff.py."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def pf(*args, success=True):
    run = subprocess.run([sys.executable, ROOT / "pf.py", *args], text=True,
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    assert (run.returncode == 0) == success, run.stdout + run.stderr
    return run.stdout if success else run.stdout + run.stderr


def engine(*args):
    run = subprocess.run(["globberator", *args], text=True, capture_output=True)
    assert run.returncode == 0, run.stdout + run.stderr
    return run.stdout


def main():
    with tempfile.TemporaryDirectory() as tmp:
        parent = Path(tmp)
        recipe = ROOT / "rust/crates/gb-tools/tests/fixtures/bodies/flyer.json"
        out = parent / "flyer handoff"
        game = parent / "game"
        summary = json.loads(engine("build", recipe, "--name", "flyer", "--out", game, "--texture", "256"))
        validator = summary["validation"]["validator"]
        assert validator and validator == json.loads((game / "flyer.report.json").read_text())["validation"]["validator"]
        args = ["handoff", recipe, "--out", out, "--check-rig", game / "flyer.glb"]
        output = pf(*args)
        assert validator in output, output
        assert (out / "recipe.json").read_bytes() == recipe.read_bytes()
        report = json.loads((out / "edit/import.json").read_text())
        assert report["ok"] and report["rig_check"]["ok"] and report["round_trip"]["ok"]
        assert "flap" in report["round_trip"]["checks"]["clip_durations"]["durations"]
        assert (out / "edit/creature.blend").is_file()
        assert "already exists" in pf(*args, success=False)
        pf("glb", "verify", out / "edit")

        # A shape of the skin and its motion come back from Blender too.
        shaped = json.loads(recipe.read_text())
        x, y, z = 0, shaped["spine"][1]["y"] - shaped["spine"][1]["h"], shaped["spine"][1]["z"]
        shaped["shapes"] = {"belly": {"ops": [{"op": "inflate", "mask": {"sphere": [x, y, z]}, "radius": 0.02, "falloff": 0.1, "strength": 0.05}]}}
        shaped["motion"]["clips"]["flap"]["overlay"] = {"shape:belly": [[0, 0], [0.5, 1], [1, 0]]}
        source = parent / "shaped.recipe.json"
        source.write_text(json.dumps(shaped))
        out = parent / "shaped"
        pf("handoff", source, "--out", out)
        checks = json.loads((out / "edit/import.json").read_text())["round_trip"]["checks"]
        assert checks["shapes"]["ok"] and set(checks["shapes"]["max_difference"]) == {"belly"}
        assert checks["shape_motion"]["ok"] and "flap" in checks["shape_motion"]["max_difference"]
        sys.path.insert(0, str(ROOT))
        from globberator.glb import Glb
        back = Glb(out / "edit/roundtrip/creature.glb")
        assert abs(back.shape_weights(back.animations()["flap"], 0, [0.0, 0.5 * back.duration(back.animations()["flap"])])["belly"][1] - 1) < 0.05
        print("Local game export and editable Blender handoff passed")


if __name__ == "__main__":
    main()
