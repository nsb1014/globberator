"""Compare posture and skinning alternatives using the Rust exporter and GLB inspector.

Input is an existing verify_walks.py controls directory. Variants stay separate
so the costs of changing posture and of changing weights can be distinguished.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess



def run(binary, *args):
    result = subprocess.run([binary, *args], capture_output=True, text=True,
                            env=dict(os.environ, RAYON_NUM_THREADS="1"))
    if result.returncode:
        raise RuntimeError((result.stderr or result.stdout)[-600:])
    return json.loads(result.stdout)


def variants(pairs):
    yield "baseline", {}
    posture = {"motion": {"style": {"settle": -0.045 if pairs == 2 else -0.015}}}
    yield "posture", posture
    yield "smooth", {"skin": {"diffusion": {"iterations": 24, "anchor": 0.025}}}

    # Avoid changing which distal vertices the fitter uses for heel and toe.
    trunk = ["pelvis", "spine1", "spine2", "chest"]
    limbs = ["fore", "hind", "middle"][:pairs]
    roots = [f"{limb}_upper_{side}" for limb in limbs for side in ("L", "R")]
    regions = [dict(bone=bone, strength=1) for bone in trunk + roots]
    yield "regional", {**posture, "skin": {"diffusion": {
        "iterations": 24, "anchor": 0.025, "strength": 0, "regions": regions}}}


def measure(name, pairs, patch, folder, review):
    report = json.loads((folder / "creature.report.json").read_text())
    playback, = json.loads((review / "playback.json").read_text())["playback"]
    seams = playback["skinBoundaries"]
    assert playback["clip"] == "walk" and seams["samples"] == 17 and seams["lod"] == 0
    clip, = report["clips"]
    schedule = clip["dispatch"]["schedule"]
    ground = report["gates"]["behavior"]["clips"]["walk"]["ground"]
    regions = seams["regions"]
    return dict(legs=2 * pairs, variant=name, mergePatch=patch,
                glbSha256=hashlib.sha256((folder / report["glb"]).read_bytes()).hexdigest(),
                gatesPassed=report["gates"]["pass"], feasible=schedule["feasible"],
                speedMps=schedule["speedMetersPerSecond"],
                dropM=schedule["bodyDrop"] * report["metersPerUnit"],
                marginM=ground["support"]["worstMargin"]["valueM"],
                driftM=max(f["peakHorizontalSlip"]["valueM"] for f in ground["feet"]),
                markerGapM=max(m["maximumMarkerGapM"] for m in report["game"]["deformedContacts"]),
                sweptM=clip["wholeBodyCorrection"]["maxSweptPenetration"] * report["metersPerUnit"],
                regions=len(regions), edges=sum(r["edges"] for r in regions),
                worst=max(regions, key=lambda r: r["maxLengthWeightedAbsoluteStrain"]))


def compare(binary, controls, out):
    out.mkdir(parents=True)
    for pairs in (2, 3):
        for name, patch in variants(pairs):
            recipe = controls / f"enabled-{pairs}.json"
            folder = controls / f"game-{pairs}"
            trial = out / name / str(pairs)
            trial.mkdir(parents=True)
            if patch:
                data = json.loads(recipe.read_text())
                for key, values in patch.items():
                    data.setdefault(key, {}).update(values)
                recipe = trial / "recipe.json"
                recipe.write_text(json.dumps(data))
                folder = trial
                run(binary, "build", recipe, "--check", "--texture", "256", "--out", trial)
            glb = folder / "creature.glb"
            run(binary, "inspect", recipe, "--glb", glb, "--clips", "walk", "--out", trial / "review")
            run(binary, "render", "--glb", glb, "--out", trial / "renders", "--clip", "walk",
                "--views", "side", "--frames", "8", "--size", "440x280")
            print(json.dumps(measure(name, pairs, patch, folder, trial / "review")), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("controls", type=Path)
    parser.add_argument("out", type=Path)
    compare(**vars(parser.parse_args()))
