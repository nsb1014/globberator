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


def main():
    with tempfile.TemporaryDirectory() as tmp:
        parent = Path(tmp)
        recipe = ROOT / "rust/crates/gb-tools/tests/fixtures/creatures/moth.recipe.json"
        out = parent / "moth handoff"
        game = parent / "game"
        summary = json.loads(pf("rust", "build", recipe, "--name", "moth", "--out", game, "--texture", "256"))
        validator = summary["validation"]["validator"]
        assert validator and validator == json.loads((game / "moth.report.json").read_text())["validation"]["validator"]
        args = ["rust", "handoff", recipe, "--out", out, "--check-rig", game / "moth.glb"]
        output = pf(*args)
        assert validator in output, output
        assert (out / "recipe.json").read_bytes() == recipe.read_bytes()
        report = json.loads((out / "edit/import.json").read_text())
        assert report["ok"] and report["rig_check"]["ok"] and report["round_trip"]["ok"]
        assert "wingbeat" in report["round_trip"]["checks"]["clip_durations"]["durations"]
        assert (out / "edit/creature.blend").is_file()
        assert "already exists" in pf(*args, success=False)
        pf("glb", "verify", out / "edit")
        print("Local game export and editable Blender handoff passed")


if __name__ == "__main__":
    main()
