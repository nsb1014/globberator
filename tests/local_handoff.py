"""Integration test. Run python3 tests/local_handoff.py."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def run_blender_tools(*args, success=True):
    run = subprocess.run([sys.executable, ROOT / "blender_tools.py", *args], text=True,
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    assert (run.returncode == 0) == success, run.stdout + run.stderr
    return run.stdout if success else run.stdout + run.stderr


def engine(*args):
    run = subprocess.run(["globberator", *args], text=True, capture_output=True)
    assert run.returncode == 0, run.stdout + run.stderr
    return run.stdout


def kept_delivery(parent):
    """Explicit travel on a plain trunk; no committed GLB or species fixture."""
    control = {"format": "globberator.recipe", "version": 1, "name": "handoff-control",
               "clay": {"voxel": 0.04}, "scale": {"metersPerUnit": 0.4},
               "spine": [{"id": f"r{i}", "y": 0.4, "z": -0.6 + 0.3 * i, "w": 0.12, "h": 0.1}
                         for i in range(5)],
               "rig": {"spine": [{"name": name, "station": f"r{i}"}
                                 for i, name in enumerate(["pelvis", "waist", "ribs", "chest"])]},
               "body": {"part": "spine_body", "params": {"caps": "round", "samples": 48, "blend": 0.06}},
               "limbs": [{"uid": f"support{i}", "role": "leg",
                          "mount": {"bind": ["r0", "r3", i], "theta": -20, "depth": 0.9},
                          "segments": [[0.08, -0.16, 0.03], [0, -0.2, -0.03]],
                          "radii": [0.08, 0.055, 0.04], "rootBlend": 0.07} for i in range(2)],
               "motion": {"fps": 30, "include": ["idle", "walk"], "clips": {
                   "idle": {"length": 1, "tracks": {}, "ground": False},
                   "walk": {"length": 1, "loop": True, "ground": False,
                            "tracks": {}, "rootMotion": [[0,0,0,0,0], [1,0,0,0.35,0]]}}}}
    source = parent / "control.json"
    source.write_text(json.dumps(control))
    kept, delivery = parent / "kept", parent / "delivery"
    result = json.loads(engine("keep", source, "--out", kept, "--clips", "walk",
                               "--voxel", "0.023", "--smoothing", "1", "--sculpt", "off",
                               "--lods", "5000,2500", "--texture", "64", "--ao-rays", "4"))
    assert result["finished"] and result["artifactReady"] and result["artifactStatus"] == "ready", result
    assert "check" not in result and "pass" not in result, result
    engine("kept", source, "--out", kept, "--deliver", delivery, "--no-video")
    manifest = delivery / "delivery.json"
    info = json.loads(manifest.read_text())
    game = delivery / info["files"]["glb"]["file"]
    valid = json.loads(engine("validate", "--glb", game, "--clips", "walk"))
    assert valid["valid"] and valid["requiredClipsReadable"], valid

    # The recipe-only rebuild cannot infer the kept clip subset.
    plain = parent / "plain"
    assert "does not match the rig" in run_blender_tools("handoff", source, "--check-rig", game, "--out", plain, success=False)
    assert not (plain / "edit/creature.blend").exists()

    # Explicit delivery is both the exact input and the required reference.
    out = parent / "delivered-edit"
    run_blender_tools("handoff", "--delivery", manifest, "--out", out)
    report = json.loads((out / "edit/import.json").read_text())
    assert report["ok"] and report["rig_check"]["ok"] and report["round_trip"]["ok"], report
    assert set(report["rig_check"]["checks"]["clip_durations"]["durations"]) == {"walk"}
    assert (out / "recipe.json").read_bytes() == source.read_bytes()
    assert json.loads((out / "dense/creature.report.json").read_text())["voxel"] == 0.023
    provenance = json.loads((out / "handoff.json").read_text())["delivery"]
    assert provenance["glbSha256"] == hashlib.sha256(game.read_bytes()).hexdigest() == info["files"]["glb"]["sha256"]
    assert provenance["engineSourceDigest"] == info["engine"]
    assert provenance["options"] == info["options"]
    assert provenance["forwardedOptions"] == ["--voxel", "0.023", "--smoothing", "1",
                                              "--clips", "walk", "--sculpt", "off"]
    from globberator.glb import Glb
    refs = [Glb(game), Glb(out / "dense/creature.glb")]
    assert [len(g.skinned_meshes()) for g in refs] == [2, 1]
    travel = []
    for g in refs:
        clip = g.animations()["walk"]
        start, end = g.time_range(clip)
        travel.append(g.world_pose(clip, end)["root"][:3, 3] - g.world_pose(clip, start)["root"][:3, 3])
    assert travel[0][2] > 0.02 and abs(travel[0] - travel[1]).max() < 1e-6, travel
    # The final GLB loader verifies the exact bytes consumed, not only preflight.
    try:
        Glb(game, expected_sha256="0" * 64)
    except ValueError as exc:
        assert "SHA256 changed" in str(exc)
    else:
        raise AssertionError("incorrect kept rig digest accepted")
    run_blender_tools("glb", "verify", out / "edit")
    print("Kept delivery settings, root travel and Blender verification passed")


def main():
    with tempfile.TemporaryDirectory() as tmp:
        parent = Path(tmp)
        recipe = ROOT / "rust/crates/gb-tools/tests/fixtures/bodies/flyer.json"
        out = parent / "flyer handoff"
        game = parent / "game"
        summary = json.loads(engine("build", recipe, "--name", "flyer", "--out", game, "--texture", "256"))
        validation = json.loads(Path(summary["report"]).read_text())["validation"]
        validator = validation["validator"]
        assert validator and validation["errors"] == 0
        if not validation["warnings"]:
            assert "validation" not in summary
        args = ["handoff", recipe, "--out", out, "--check-rig", game / "flyer.glb"]
        output = run_blender_tools(*args)
        assert validator in output, output
        assert (out / "recipe.json").read_bytes() == recipe.read_bytes()
        report = json.loads((out / "edit/import.json").read_text())
        assert report["ok"] and report["rig_check"]["ok"] and report["round_trip"]["ok"]
        assert "flap" in report["round_trip"]["checks"]["clip_durations"]["durations"]
        assert (out / "edit/creature.blend").is_file()
        assert "already exists" in run_blender_tools(*args, success=False)
        run_blender_tools("glb", "verify", out / "edit")

        # A shape of the skin and its motion come back from Blender too.
        shaped = json.loads(recipe.read_text())
        x, y, z = 0, shaped["spine"][1]["y"] - shaped["spine"][1]["h"], shaped["spine"][1]["z"]
        shaped["shapes"] = {"belly": {"ops": [{"op": "inflate", "mask": {"sphere": [x, y, z]}, "radius": 0.02, "falloff": 0.1, "strength": 0.05}]}}
        shaped["motion"]["clips"]["flap"]["tracks"]["shape:belly"] = [[0, 0], [shaped["motion"]["clips"]["flap"]["length"] / 2, 1], [shaped["motion"]["clips"]["flap"]["length"], 0]]
        source = parent / "shaped.recipe.json"
        source.write_text(json.dumps(shaped))
        out = parent / "shaped"
        run_blender_tools("handoff", source, "--out", out)
        checks = json.loads((out / "edit/import.json").read_text())["round_trip"]["checks"]
        assert checks["shapes"]["ok"] and set(checks["shapes"]["max_difference"]) == {"belly"}
        assert checks["shape_motion"]["ok"] and "flap" in checks["shape_motion"]["max_difference"]
        sys.path.insert(0, str(ROOT))
        from globberator.glb import Glb
        back = Glb(out / "edit/roundtrip/creature.glb")
        assert abs(back.shape_weights(back.animations()["flap"], 0, [0.0, 0.5 * back.duration(back.animations()["flap"])])["belly"][1] - 1) < 0.05
        kept_delivery(parent)
        print("Local game export and editable Blender handoff passed")


if __name__ == "__main__":
    main()
