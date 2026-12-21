#!/usr/bin/env python3
"""Phase 9 per-stage performance profiling, 1 vs N worker comparison, and resource-limit checks.
Usage: python3 rust/tools/phase9_perf_profile.py GLOBBERATOR_BIN WORK_DIR
"""
import json
import os
from pathlib import Path
import platform
import resource
import statistics
import subprocess
import sys
import time


def run_timed(cmd, env=None):
    t0 = time.perf_counter()
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=env)
    _, status, rusage = os.wait4(proc.pid, 0)
    dt = time.perf_counter() - t0
    out = proc.stdout.read()
    err = proc.stderr.read()
    proc.stdout.close()
    proc.stderr.close()
    rc = os.waitstatus_to_exitcode(status)
    return rc, dt, rusage.ru_maxrss, out, err


def bench(cmd, runs=3, env=None):
    times, rss = [], []
    last_out = ""
    for _ in range(runs):
        rc, dt, rkb, out, err = run_timed(cmd, env=env)
        if rc != 0:
            raise RuntimeError(f"Command failed ({rc}): {cmd}\n{err}")
        times.append(round(dt, 4))
        if rkb is not None:
            rss.append(rkb)
        last_out = out
    return {
        "coldSeconds": times[0],
        "warmMedianSeconds": round(statistics.median(times[1:]) if len(times) > 1 else times[0], 4),
        "allSeconds": times,
        "peakRssMb": round(max(rss) / 1024.0, 2) if rss else None,
        "lastStdout": last_out,
    }


def main():
    gb = str(Path(sys.argv[1]).resolve())
    work = Path(sys.argv[2]).resolve()
    root = Path(__file__).resolve().parents[2]
    work.mkdir(parents=True, exist_ok=True)

    # Prepare representative workloads: small (blank), sculpted (v2 blank+sculpt),
    # dense (beagle), many-appendage (moth + hexapod).
    blank = work / "blank.json"
    subprocess.run([gb, "new", "--template", "blank", "--out", str(blank)], check=True, stdout=subprocess.DEVNULL)
    sculpted = work / "sculpted.json"
    subprocess.run([gb, "migrate", str(blank), "--to", "2", "--out", str(sculpted)], check=True, stdout=subprocess.DEVNULL)
    sc = json.loads(sculpted.read_text())
    sc["sculpt"] = {"ops": [{"id": "ridge", "op": "inflate", "mask": {"sphere": [0.0, 0.55, 0.0], "radius": 0.12}, "strength": 0.02}]}
    sculpted.write_text(json.dumps(sc, indent=2))

    beagle = root / "rust/examples/beagle/recipe.json"
    moth = root / "rust/examples/moth/recipe.json"
    hexapod = root / "rust/crates/gb-tools/tests/fixtures/phase7/hexapod.recipe.json"

    report = {
        "hardware": {
            "platform": platform.platform(),
            "machine": platform.machine(),
            "cpus": os.cpu_count(),
        },
        "binary": gb,
        "stages": {},
        "workers": {},
        "resourceLimits": [],
    }

    # 1. Per-stage profiling (default worker pool = all CPUs)
    env_all = dict(os.environ)
    env_one = dict(os.environ, RAYON_NUM_THREADS="1")

    # Small (blank): parse/resolve, build static, render
    report["stages"]["small_blank_resolve"] = bench([gb, "rig", "resolve", str(blank)], runs=3, env=env_all)
    report["stages"]["small_blank_build_static"] = bench([gb, "build", str(blank), "--no-anim", "--lods", "3000", "--out", str(work / "out_blank")], runs=3, env=env_all)
    report["stages"]["small_blank_build_static"]["outputBytes"] = (work / "out_blank/creature.glb").stat().st_size
    report["stages"]["small_blank_render"] = bench([gb, "render", str(blank), "--views", "side,front", "--size", "480x320", "--out", str(work / "ren_blank")], runs=3, env=env_all)

    # Sculpt replay: bounded vs off
    report["stages"]["sculpt_replay_off"] = bench([gb, "build", str(sculpted), "--no-anim", "--sculpt", "off", "--lods", "3000", "--out", str(work / "out_sc_off")], runs=3, env=env_all)
    report["stages"]["sculpt_replay_bounded"] = bench([gb, "build", str(sculpted), "--no-anim", "--sculpt", "bounded", "--lods", "3000", "--out", str(work / "out_sc_on")], runs=3, env=env_all)

    # Dense (beagle): resolve, static mesh+skin (no-anim), full build (+6 clips baking), review render
    report["stages"]["dense_beagle_resolve"] = bench([gb, "rig", "resolve", str(beagle)], runs=3, env=env_all)
    report["stages"]["dense_beagle_mesh_skin"] = bench([gb, "build", str(beagle), "--no-anim", "--lods", "20000,8000,3000", "--texture", "256", "--out", str(work / "out_beagle_static")], runs=3, env=env_all)
    report["stages"]["dense_beagle_full_anim"] = bench([gb, "build", str(beagle), "--lods", "20000,8000,3000", "--texture", "256", "--out", str(work / "out_beagle_full")], runs=3, env=env_all)
    report["stages"]["dense_beagle_full_anim"]["outputBytes"] = (work / "out_beagle_full/beagle.glb").stat().st_size

    # Many-appendage (moth & hexapod): 1 worker vs all workers
    for label, recipe, extra in [
        ("dense_beagle_full", beagle, ["--lods", "20000,8000,3000", "--texture", "256"]),
        ("many_appendage_moth", moth, ["--lods", "20000,8000,3000", "--texture", "256"]),
        ("many_appendage_hexapod", hexapod, ["--lods", "6000,3000,1200", "--texture", "128"]),
    ]:
        w1 = bench([gb, "build", str(recipe)] + extra + ["--out", str(work / f"w1_{label}")], runs=3, env=env_one)
        wn = bench([gb, "build", str(recipe)] + extra + ["--out", str(work / f"wn_{label}")], runs=3, env=env_all)
        w1.pop("lastStdout", None)
        wn.pop("lastStdout", None)
        speedup = round(w1["warmMedianSeconds"] / wn["warmMedianSeconds"], 2) if wn["warmMedianSeconds"] > 0 else None
        report["workers"][label] = {"threads1": w1, f"threads{os.cpu_count()}": wn, "speedup": speedup}

    for v in report["stages"].values():
        v.pop("lastStdout", None)

    # 2. Invalid input & resource-limit checks (useful structured errors, no panics)
    bad_json = work / "malformed.json"
    bad_json.write_text("{not json")
    zero_vox = work / "zero_voxel.json"
    zv = json.loads(blank.read_text())
    zv["clay"]["voxel"] = 0.0
    zero_vox.write_text(json.dumps(zv))
    neg_vox = work / "neg_voxel.json"
    nv = json.loads(blank.read_text())
    nv["clay"]["voxel"] = -0.01
    neg_vox.write_text(json.dumps(nv))
    huge_track = work / "huge_track.json"
    ht = json.loads(blank.read_text())
    ht["motion"] = {"include": ["long"], "clips": {"long": {"tracks": {"bone:pelvis.translation": [[0, 0, 0, 0], [1000000, 0, 0, 0]]}, "length": 1000000.0, "loop": False}}, "fps": 30}
    huge_track.write_text(json.dumps(ht))

    for case, cmd in [
        ("malformed_json", [gb, "build", str(bad_json), "--out", str(work / "err_bad")]),
        ("zero_voxel", [gb, "build", str(zero_vox), "--out", str(work / "err_zero")]),
        ("negative_voxel", [gb, "build", str(neg_vox), "--out", str(work / "err_neg")]),
        ("oversized_motion_budget", [gb, "build", str(huge_track), "--out", str(work / "err_huge")]),
    ]:
        rc, dt, _, out, err = run_timed(cmd, env=env_all)
        report["resourceLimits"].append({
            "case": case,
            "exitCode": rc,
            "elapsedSeconds": round(dt, 4),
            "rejected": rc != 0,
            "stderrSample": err.strip()[:240],
        })

    out_path = work / "perf_report.json"
    out_path.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
