"""Compare exported walks to 96f1950 and measure opt-in game builds.

Run with a release binary and a fresh output directory. The SHA-256 controls
were captured on Linux x86-64. Metadata can grow without changing BIN data.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess

BASE = {
    1: ("85e1f4be32ca83d37bb94ce313e08a5a865d7e851321251664efb5dd6645c01c", 0.843053, 21),
    2: ("4a69f59d5a8fff375d35ed9e7ced01be476298670a802b6480b2924175390845", 0.802740, 29),
    3: ("b59414a481a67d9bfb6542d457f979d5145b17818d5932bfff798b5b6e2025a6", 0.790634, 35),
}


def walk(path):
    data = Path(path).read_bytes()
    size, = struct.unpack_from("<I", data, 12)
    doc = json.loads(data[20:20 + size])
    clip, = doc["animations"]
    assert clip["name"] == "walk"
    return (hashlib.sha256(data[28 + size:]).hexdigest(),
            clip["extras"]["globberator"]["duration"], len(clip["channels"]))


def fixture(template, pairs):
    r = json.loads(template.read_text())
    r["motion"] = {"include": ["walk"]}
    r["expectations"] = {"clips": ["walk"]}
    r["clay"]["voxel"] = 0.019
    if pairs == 1:
        r["limbs"].pop(0)
        r["scale"]["measure"] = "height"
    elif pairs == 3:
        middle = json.loads(json.dumps(r["limbs"][0]))
        middle["uid"] = "middle"
        middle["mount"]["bind"] = ["r3", "r4", 0.1]
        r["limbs"].append(middle)
    return r


def verify(binary, out):
    def run(*args, threads=2):
        return json.loads(subprocess.check_output(
            [binary, *args], env=dict(os.environ, RAYON_NUM_THREADS=str(threads))))

    out.mkdir(parents=True)
    template = out / "template.json"
    legacy = Path(__file__).resolve().parents[1] / "crates/gb-tools/tests/fixtures/legacy/quadruped.recipe.json"
    template.write_text(legacy.read_text())
    for pairs, expected in BASE.items():
        r = fixture(template, pairs)
        recipe = out / f"legacy-{pairs}.json"
        recipe.write_text(json.dumps(r))
        baseline = run("build", recipe, "--dense", "--out", out / recipe.stem)
        observed = walk(baseline["glb"])
        assert observed == expected, (pairs, observed, expected)
        print(json.dumps(dict(legs=2 * pairs, legacyBin=observed[0],
                              duration=observed[1], channels=observed[2])), flush=True)
        r["motion"]["wholeBody"] = True
        active = out / f"enabled-{pairs}.json"
        active.write_text(json.dumps(r))
        first = run("build", active, "--dense", "--out", out / active.stem, threads=1)
        second = run("build", active, "--dense", "--out", out / f"repeat-{pairs}")
        assert Path(first["glb"]).read_bytes() == Path(second["glb"]).read_bytes()
        if pairs == 1:
            assert walk(first["glb"]) == expected
            continue
        checked = run("build", active, "--check", "--texture", "256", "--out", out / f"game-{pairs}")
        report = json.loads(Path(checked["report"]).read_text())
        clip, = report["clips"]
        schedule = clip["dispatch"]["schedule"]
        assert checked["gates"]["pass"], checked["gates"]
        assert schedule["feasible"], schedule
        assert abs(schedule["speedMetersPerSecond"] - checked["clips"]["walk"]) < 0.0001
        behavior = report["gates"]["behavior"]["clips"]["walk"]
        ground = behavior["ground"]
        support = ground["support"]
        # Fixture regressions, independent of the planner's finite foot radius.
        assert support["worstMargin"]["valueM"] > 0, support["worstMargin"]
        assert support["airborneOrUnknownSamples"] == 0
        correction = clip["wholeBodyCorrection"]
        assert correction["maxSweptPenetration"] < 1e-5, correction
        assert correction["passes"] <= 4 and correction["maxKneeSwivelDeg"] <= 55.00001
        assert len(ground["feet"]) == pairs * 2
        assert len(report["game"]["deformedContacts"]) == 3 * pairs * 2
        print(json.dumps(dict(legs=2 * pairs, enabled=True, schedule=schedule,
                              denseSha256=hashlib.sha256(Path(first["glb"]).read_bytes()).hexdigest(),
                              lods=checked["lods"], secondary=clip["secondary"],
                              worstReimportMargin=support["worstMargin"],
                              markerSlipM=max(f["peakHorizontalSlip"]["valueM"] for f in ground["feet"]),
                              peakMarkerSkinGapM=max(m["maximumMarkerGapM"] for m in report["game"]["deformedContacts"]),
                              findings=behavior["findings"],
                              correction=clip["wholeBodyCorrection"],
                              supportCheck=clip["secondarySupportCheck"],
                              gates=checked["gates"], validator=checked["validation"])), flush=True)

    print(json.dumps(dynamic_trial(binary, out, template)), flush=True)


def dynamic_trial(binary, out, template):
    """Recheck capture with actual joint velocities, including the cycle boundary."""
    r = fixture(template, 2)
    r["motion"].update(wholeBody=True, walkSpeed=1.4, style={"frequency": 2.1})
    recipe = out / "brisk.json"
    recipe.write_text(json.dumps(r))
    checked = json.loads(subprocess.check_output(
        [binary, "build", recipe, "--check", "--texture", "256", "--out", out / "brisk"],
        env=dict(os.environ, RAYON_NUM_THREADS="2")))
    report = json.loads(Path(checked["report"]).read_text())
    clip, = report["clips"]
    schedule = clip["dispatch"]["schedule"]
    measured = report["gates"]["behavior"]["clips"]["walk"]
    support = measured["ground"]["support"]
    assert checked["gates"]["pass"] and schedule["feasible"]
    correction = clip["wholeBodyCorrection"]
    assert correction["maxSweptPenetration"] < 1e-5, correction
    assert correction["maxPlantedError"] < 1e-5 and correction["passes"] <= 4, correction
    assert schedule["stability"]["criterion"] == support["criterion"] == "predictedCaptureRegion"
    assert all(s["horizonComplete"] and s["marginM"] is not None for s in support["samples"])
    assert support["worstMargin"]["valueM"] > 0, support["worstMargin"]
    assert all(0 < e["captureWeight"] < 1 for s in support["samples"] for e in s["upcomingFootfalls"])
    assert any(e["cycle"] == 1 for s in support["samples"] for e in s["upcomingFootfalls"])
    return dict(legs=4, enabled=True, motion=r["motion"], schedule=schedule,
                correction=clip["wholeBodyCorrection"], supportCheck=clip["secondarySupportCheck"],
                observedFrames=len(support["samples"]), worstReimportMargin=support["worstMargin"],
                markerSlipM=max(f["peakHorizontalSlip"]["valueM"] for f in measured["ground"]["feet"]),
                findings=measured["findings"], gates=checked["gates"], validator=checked["validation"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    verify(args.binary, args.out)
