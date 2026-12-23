#!/usr/bin/env python3
"""Phase 9 command-level performance profiling, 1 vs N worker comparison,
resource-limit diagnostic verification, and bounded cancellation checks.

Note: this script profiles command-level boundaries (parse/resolve, static
build, animated build, sculpt replay, and render review). Fine-grained internal
sub-stage instrumentation inside `build` (field sampling vs. meshing vs.
skinning vs. texture/motion baking) is tracked separately in phase-9.md.

Usage:
  python3 rust/tools/phase9_perf_profile.py --self-test
  python3 rust/tools/phase9_perf_profile.py GLOBBERATOR_BIN WORK_DIR
"""
import json
import os
from pathlib import Path
import platform
import signal
import statistics
import subprocess
import sys
import tempfile
import threading
import time


def run_timed(cmd, env=None, timeout=180.0):
    """Run `cmd` with temporary-file stdout/stderr capture (avoiding pipe
    buffer deadlocks on verbose output), exact Linux per-child peak RSS via
    `os.wait4`, and a bounded timeout that terminates hung children."""
    t0 = time.perf_counter()
    cancelled = False
    with tempfile.TemporaryFile(mode="w+b") as out_f, tempfile.TemporaryFile(mode="w+b") as err_f:
        proc = subprocess.Popen(cmd, stdout=out_f, stderr=err_f, env=env)

        done = threading.Event()

        # Only `os.wait4` below may collect the child: `proc.wait` and even
        # `proc.terminate` can collect it first, and then its usage is lost.
        def kill_child():
            nonlocal cancelled
            cancelled = True
            for sig in (signal.SIGTERM, signal.SIGKILL):
                if done.is_set():
                    return
                try:
                    os.kill(proc.pid, sig)
                except ProcessLookupError:
                    return
                done.wait(timeout=1.0)

        timer = threading.Timer(timeout, kill_child) if timeout is not None else None
        if timer is not None:
            timer.daemon = True
            timer.start()
        try:
            _, status, rusage = os.wait4(proc.pid, 0)
        finally:
            done.set()
            if timer is not None:
                timer.cancel()
        dt = time.perf_counter() - t0
        out_f.seek(0)
        err_f.seek(0)
        out = out_f.read().decode("utf-8", errors="replace")
        err = err_f.read().decode("utf-8", errors="replace")
        rc = os.waitstatus_to_exitcode(status)
        return rc, dt, rusage.ru_maxrss, out, err, cancelled


def self_test():
    """Verify verbose output (>128 KB) never deadlocks and timeout cancels cleanly."""
    rc, dt, rss, out, err, cancelled = run_timed(
        [sys.executable, "-c", "print(123456 * 'x')"], timeout=5.0
    )
    assert rc == 0 and not cancelled, f"verbose test failed: rc={rc} cancelled={cancelled} err={err}"
    assert len(out.strip()) == 123456, f"unexpected stdout len: {len(out.strip())}"
    assert rss > 0

    rc2, dt2, _, _, _, cancelled2 = run_timed(
        [sys.executable, "-c", "import time; time.sleep(10)"], timeout=0.3
    )
    assert cancelled2 and rc2 != 0 and dt2 < 3.0, f"cancellation failed: rc={rc2} dt={dt2} cancelled={cancelled2}"
    print(json.dumps({
        "verboseStdoutBytes": len(out.strip()),
        "verboseSeconds": round(dt, 4),
        "cancelExitCode": rc2,
        "cancelSeconds": round(dt2, 4),
        "cancelled": cancelled2,
        "ok": True,
    }, indent=2))


def bench(cmd, runs=3, env=None, timeout=180.0):
    times, rss = [], []
    last_out = ""
    for _ in range(runs):
        rc, dt, rkb, out, err, cancelled = run_timed(cmd, env=env, timeout=timeout)
        if rc != 0 or cancelled:
            raise RuntimeError(f"Command failed (rc={rc}, cancelled={cancelled}): {cmd}\n{err}")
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
    if len(sys.argv) == 2 and sys.argv[1] == "--self-test":
        self_test()
        return

    gb = str(Path(sys.argv[1]).resolve())
    work = Path(sys.argv[2]).resolve()
    root = Path(__file__).resolve().parents[2]
    work.mkdir(parents=True, exist_ok=True)

    blank = work / "blank.json"
    subprocess.run([gb, "new", "--template", "blank", "--out", str(blank)], check=True, stdout=subprocess.DEVNULL)
    sculpted = work / "sculpted.json"
    subprocess.run([gb, "migrate", str(blank), "--to", "2", "--out", str(sculpted)], check=True, stdout=subprocess.DEVNULL)
    sc = json.loads(sculpted.read_text())
    sc["sculpt"] = {"ops": [{"id": "ridge", "op": "inflate", "mask": {"sphere": [0.0, 0.55, 0.0], "radius": 0.12}, "strength": 0.02}]}
    sculpted.write_text(json.dumps(sc, indent=2))

    beagle = root / "rust/crates/gb-tools/tests/fixtures/creatures/beagle.recipe.json"
    moth = root / "rust/crates/gb-tools/tests/fixtures/creatures/moth.recipe.json"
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

    env_all = dict(os.environ)
    env_one = dict(os.environ, RAYON_NUM_THREADS="1")

    report["stages"]["small_blank_resolve"] = bench([gb, "rig", "resolve", str(blank)], runs=3, env=env_all)
    report["stages"]["small_blank_build_static"] = bench([gb, "build", str(blank), "--no-anim", "--lods", "3000", "--out", str(work / "out_blank")], runs=3, env=env_all)
    report["stages"]["small_blank_build_static"]["outputBytes"] = (work / "out_blank/creature.glb").stat().st_size
    report["stages"]["small_blank_render"] = bench([gb, "render", str(blank), "--views", "side,front", "--size", "480x320", "--out", str(work / "ren_blank")], runs=3, env=env_all)

    report["stages"]["sculpt_replay_off"] = bench([gb, "build", str(sculpted), "--no-anim", "--sculpt", "off", "--lods", "3000", "--out", str(work / "out_sc_off")], runs=3, env=env_all)
    report["stages"]["sculpt_replay_bounded"] = bench([gb, "build", str(sculpted), "--no-anim", "--sculpt", "bounded", "--lods", "3000", "--out", str(work / "out_sc_on")], runs=3, env=env_all)

    report["stages"]["dense_beagle_resolve"] = bench([gb, "rig", "resolve", str(beagle)], runs=3, env=env_all)
    report["stages"]["dense_beagle_mesh_skin"] = bench([gb, "build", str(beagle), "--no-anim", "--lods", "20000,8000,3000", "--texture", "256", "--out", str(work / "out_beagle_static")], runs=3, env=env_all)
    report["stages"]["dense_beagle_full_anim"] = bench([gb, "build", str(beagle), "--lods", "20000,8000,3000", "--texture", "256", "--out", str(work / "out_beagle_full")], runs=3, env=env_all)
    report["stages"]["dense_beagle_full_anim"]["outputBytes"] = (work / "out_beagle_full/beagle.glb").stat().st_size

    def load_report(out_dir: Path):
        matches = sorted(out_dir.glob("*.report.json"))
        if len(matches) != 1:
            raise RuntimeError(f"expected one *.report.json in {out_dir}, got {matches}")
        return json.loads(matches[0].read_text())

    # High-resolution valid workload (voxel 0.004 on blank).
    high_res = work / "blank_high_res.json"
    hr = json.loads(blank.read_text())
    hr["clay"]["voxel"] = 0.004
    high_res.write_text(json.dumps(hr))
    report["stages"]["high_res_blank_v004"] = bench([gb, "build", str(high_res), "--no-anim", "--lods", "20000", "--texture", "256", "--out", str(work / "out_high_res")], runs=3, env=env_all)
    hr_rep = load_report(work / "out_high_res")
    report["stages"]["high_res_blank_v004"]["grid"] = hr_rep.get("grid")
    report["stages"]["high_res_blank_v004"]["vertices"] = hr_rep.get("vertices")
    report["stages"]["high_res_blank_v004"]["triangles"] = hr_rep.get("triangles")

    # Capture internal per-stage timings (ms) directly from build *.report.json.
    report["internalTimingsMs"] = {
        "small_blank_static": load_report(work / "out_blank").get("timings"),
        "sculpt_bounded": load_report(work / "out_sc_on").get("timings"),
        "high_res_blank_v004": hr_rep.get("timings"),
        "dense_beagle_full": load_report(work / "out_beagle_full").get("timings"),
    }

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

    # Invalid input & resource-limit checks: verify ordinary exit code 1, valid JSON
    # error envelope, and expected diagnostic text (so crashes cannot pass).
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
    max_res_sparse = work / "over_res_sparse.json"
    ms = json.loads(blank.read_text())
    ms["clay"]["voxel"] = 0.0002
    max_res_sparse.write_text(json.dumps(ms))
    max_res_sculpt = work / "over_res_sculpt.json"
    msc = json.loads(sculpted.read_text())
    msc["clay"]["voxel"] = 0.001
    max_res_sculpt.write_text(json.dumps(msc))

    for case, cmd, expected_msg in [
        ("malformed_json", [gb, "build", str(bad_json), "--out", str(work / "err_bad")], "key must be a string"),
        ("zero_voxel", [gb, "build", str(zero_vox), "--out", str(work / "err_zero")], "voxel size must be finite and positive"),
        ("negative_voxel", [gb, "build", str(neg_vox), "--out", str(work / "err_neg")], "voxel size must be finite and positive"),
        ("oversized_motion_budget", [gb, "build", str(huge_track), "--out", str(work / "err_huge")], "more than 8 million bone samples"),
        ("max_resolution_sparse_exceeded", [gb, "build", str(max_res_sparse), "--no-anim", "--out", str(work / "err_sparse")], "is too large; raise the voxel size"),
        ("max_resolution_sculpt_exceeded", [gb, "build", str(max_res_sculpt), "--no-anim", "--out", str(work / "err_sculpt")], "sculpted grid of"),
    ]:
        rc, dt, _, _, err, cancelled = run_timed(cmd, env=env_all, timeout=30.0)
        parsed = None
        try:
            parsed = json.loads(err.strip())
        except Exception:
            pass
        ok = (
            rc == 1
            and not cancelled
            and isinstance(parsed, dict)
            and isinstance(parsed.get("error"), str)
            and expected_msg in parsed["error"]
        )
        if not ok:
            raise RuntimeError(f"Diagnostic check failed for {case}: rc={rc} cancelled={cancelled} stderr={err!r}")
        report["resourceLimits"].append({
            "case": case,
            "exitCode": rc,
            "elapsedSeconds": round(dt, 4),
            "expectedDiagnosticMatched": True,
            "error": parsed["error"],
        })

    out_path = work / "perf_report.json"
    out_path.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
