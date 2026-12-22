"""Run boundary and topology fixtures through the Rust CLI and its GLB reader."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


def run(binary, *args):
    result = subprocess.run([binary, *args], capture_output=True, text=True,
                            env=dict(os.environ, RAYON_NUM_THREADS="1"))
    if result.returncode:
        raise RuntimeError((result.stderr or result.stdout)[-600:])
    return json.loads(result.stdout)


def fixture(base, family, kind, controls):
    if kind == "core":
        clip = {"bell_radial": "pulse", "sea_star_rayed_core": "crawl",
                "urchin_test": "idle", "ray_continuous_pectoral_disc": "swim"}[family]
        recipe = {"format": base["format"], "body": {"part": family, "params": controls}}
        voxel = 0.012 * controls.get("size", 1)
        if clip == "swim":
            voxel = 0.022 * controls.get("span", 4.2) / 4.2
    else:
        clip = {"arm_grasping": "reach", "pincer_limb": "grasp", "avian_swim_flipper": "swim",
                "bat_flight_wing": "fly", "wing_feathered": "fly",
                "arm_hydrostatic": "curl", "seahorse_grasping_tail": "curl",
                "tail_segmented": "curl", "tail_flexible": "curl"}.get(family,
                "walk" if family.startswith("leg_") else "idle")
        limb = {"uid": "sample", "generator": family, "params": controls,
                "mount": base["limbs"][0]["mount"]}
        recipe = {"format": base["format"], "spine": base["spine"], "body": base["body"],
                  "rig": base["rig"], "limbs": [limb]}
        # Keep the host and its resolution proportional across size extremes.
        size = controls.get("size", 1)
        recipe["spine"] = [{k: v * size if k in ("y", "z", "w", "h") else v
                            for k, v in station.items()} for station in base["spine"]]
        # Thin bird toes need a finer grid for tip-dominated contact samples.
        voxel = (0.011 if family == "leg_bird" else 0.016) * size
    recipe.update(clay={"voxel": voxel}, motion={"include": [clip]}, expectations={"clips": [clip]})
    return recipe, clip


def sweep(args):
    matrix = json.loads(args.matrix.read_text())
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        path = folder / "host.json"
        legacy = Path(__file__).resolve().parents[1] / "crates/gb-tools/tests/fixtures/legacy/quadruped.recipe.json"
        path.write_text(legacy.read_text())
        base = json.loads(path.read_text())
        for row in matrix["rows"]:
            family, kind = row["id"], row["kind"]
            if kind not in ("core", "limb") or (args.family and family not in args.family):
                continue
            seen = set()
            for controls in row["geometry"]["samples"]:
                key = json.dumps(controls, sort_keys=True)
                if key in seen or (len(controls) > 1 and not args.combined):
                    continue
                seen.add(key)
                recipe, clip = fixture(base, family, kind, controls)
                yield check_export(args.binary, path, recipe, clip, family, controls)


def check_export(binary, path, recipe, clip, family, controls):
    """Keep the original diagnostic when a thin contact needs a finer grid."""
    initial = recipe["clay"]["voxel"]
    entry = dict(family=family, controls=controls, clip=clip)
    for factor in (1.0, 0.75, 0.60):
        entry["voxel"] = recipe["clay"]["voxel"] = initial * factor
        path.write_text(json.dumps(recipe))
        try:
            out = run(binary, "build", path, "--dense", "--out", path.parent)
            if out["validation"]["errors"] or out["missingClips"]:
                raise RuntimeError(str((out["validation"], out["missingClips"])))
            frames = run(binary, "render", "--glb", out["glb"], "--out", path.parent,
                         "--clip", clip, "--frames", "4", "--size", "160x120",
                         "--views", "three_quarter")
            if not frames["files"]:
                raise RuntimeError("No reimported frames")
            entry.update(bones=out["bones"], triangles=out["lods"][0], validator=out["validation"])
            break
        except RuntimeError as error:
            if "tip.contactMode tipMesh needs" not in str(error) or factor == 0.60:
                entry["error"] = str(error)
                break
            entry.setdefault("coarserAttempts", []).append(
                dict(voxel=entry["voxel"], diagnostic=str(error)))
    return entry


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("matrix", type=Path)
    parser.add_argument("--family", action="append")
    parser.add_argument("--combined", action="store_true")
    failures = 0
    for result in sweep(parser.parse_args()):
        print(json.dumps(result, sort_keys=True), flush=True)
        failures += int("error" in result)
    raise SystemExit(bool(failures))
