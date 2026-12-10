"""`pf rust` launcher and GLB comparison checks that need neither Blender nor Rust.

Run from the checkout: python3 tests/rust_launcher.py   (NumPy only)

A stand-in binary plays the Rust CLI, so preflight, delivery packaging, failed
builds and verification are exercised without cargo. The GLB comparison checks
build a small asset with the real binary when GLOBBERATOR_RS_BIN is set, and
are skipped otherwise.
"""
import json
import os
from pathlib import Path
import shutil
import stat
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "tests"))

from globberator import glb_compare, rust  # noqa: E402
from globberator.glb import Glb  # noqa: E402
import rust_fixture  # noqa: E402

FAKE = r'''#!/usr/bin/env python3
import json, os, shutil, sys
args = sys.argv[1:]
if args[:1] == ["help"]:
    print("build RECIPE.json --out DIR [--dense]\nvideo RECIPE.json|--glb FILE.glb --out FILE.mp4\n"
          "run candidate DIR\nrun finish DIR [--texture 1024] [--seconds 3]")
    sys.exit(0)
if args[:2] == ["run", "finish"]:
    run = args[2]
    if os.environ.get("FAKE_FAIL") == "build":
        print("error: clay field is empty", file=sys.stderr)
        sys.exit(1)
    final = os.path.join(run, "final")
    os.makedirs(final, exist_ok=True)
    shutil.copy(os.environ["FAKE_GLB"], os.path.join(final, "beagle.glb"))
    for name, body in (("beagle.asset.json", "{}"), ("beagle.report.json", "{}"), ("contact_sheet.png", "png")):
        open(os.path.join(final, name), "w").write(body)
    mp4 = os.path.join(final, "review.mp4")
    if shutil.which("ffmpeg"):
        import subprocess
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "lavfi", "-i", "color=c=gray:s=64x64:d=1",
                        "-r", "30", "-frames:v", "3", "-pix_fmt", "yuv420p", mp4], check=True)
    else:
        open(mp4, "w").write("mp4")
    gates = {"pass": os.environ.get("FAKE_FAIL") != "gates", "failed": ["clips loop"] if os.environ.get("FAKE_FAIL") == "gates" else []}
    summary = {"recipe": os.path.join(run, "candidates/000/recipe.json"),
               "build": {"glb": os.path.join(final, "beagle.glb"), "report": os.path.join(final, "beagle.report.json"),
                         "clips": {"walk": 0.2}, "gates": gates},
               "video": {"video": mp4, "frames": 3, "clips": ["walk"]},
               "contactSheet": os.path.join(final, "contact_sheet.png"), "brief": "test", "references": []}
    open(os.path.join(final, "summary.json"), "w").write(json.dumps(summary))
    print(json.dumps(summary))
    sys.exit(0)
print("unknown command", file=sys.stderr)
sys.exit(2)
'''

failures = []


def check(name, ok, detail=""):
    print(("ok   " if ok else "FAIL ") + name + (f": {detail}" if detail and not ok else ""))
    if not ok:
        failures.append(name)


def write_glb(doc, binary, path):
    """Rewrite a GLB with an edited JSON chunk."""
    js = json.dumps(doc, separators=(",", ":")).encode()
    js += b" " * (-len(js) % 4)
    binary += b"\0" * (-len(binary) % 4)
    total = 12 + 8 + len(js) + 8 + len(binary)
    Path(path).write_bytes(struct.pack("<4sII", b"glTF", 2, total) + struct.pack("<II", len(js), 0x4E4F534A) + js
                           + struct.pack("<II", len(binary), 0x004E4942) + binary)


def launcher(tmp):
    fake = tmp / "globberator"
    fake.write_text(FAKE)
    fake.chmod(fake.stat().st_mode | stat.S_IEXEC)
    run = tmp / "run"
    (run / "candidates/000").mkdir(parents=True)
    (run / "run.json").write_text(json.dumps({"format": "globberator.run", "accepted": "000"}))
    (run / "candidates/000/recipe.json").write_text(json.dumps({"name": "beagle"}))
    stand_in_glb = tmp / "stand-in.glb"
    stand_in_glb.write_bytes(b"glTF stand-in")
    env = dict(os.environ, FAKE_GLB=str(stand_in_glb), FFMPEG=shutil.which("ffmpeg") or sys.executable)
    env.pop(rust.BIN_ENV, None)
    pf = [sys.executable, str(ROOT / "pf.py"), "rust"]

    def call(*args, **extra):
        out = subprocess.run(pf + list(map(str, args)), capture_output=True, text=True, env=dict(env, **extra))
        try:
            return out.returncode, json.loads(out.stdout)
        except json.JSONDecodeError:
            return out.returncode, {"raw": out.stdout + out.stderr}

    code, out = call("check", "--bin", fake)
    check("preflight accepts a compatible binary", code == 0 and out["binary"]["sha256"], out)
    code, out = call("check", "--bin", tmp / "missing")
    check("preflight rejects a missing binary", code == 1 and "not found" in out["error"], out)
    code, out = call("check")
    check("preflight explains how to name the binary", code == 1 and rust.BIN_ENV in out["error"], out)
    code, out = call("check", "--bin", fake, FFMPEG=str(tmp / "no-ffmpeg"))
    check("preflight rejects a missing ffmpeg", code == 1 and "ffmpeg" in out["error"], out)
    other = tmp / "other"
    other.write_text("#!/bin/sh\necho usage\n")
    other.chmod(0o755)
    code, out = call("check", "--bin", other)
    check("preflight rejects an incompatible binary", code == 1 and "not a compatible" in out["error"], out)

    code, out = call("finish", run, "--out", tmp / "failed", "--bin", fake, FAKE_FAIL="build")
    check("a failed build reports the Rust error", code == 1 and "clay field is empty" in out["error"], out)
    check("a failed build writes no delivery", not (tmp / "failed").exists())
    code, out = call("finish", run, "--out", tmp / "gated", "--bin", fake, FAKE_FAIL="gates")
    check("failed hard gates block the delivery", code == 1 and "clips loop" in out["error"] and not (tmp / "gated").exists(), out)
    check("no partial folders are left behind", not list(tmp.glob(".*partial*")))

    code, out = call("finish", run, "--out", tmp / "delivery", "--bin", fake)
    check("finish writes a delivery", code == 0 and Path(out.get("glb", "")).is_file(), out)
    manifest = json.loads((tmp / "delivery/delivery.json").read_text())
    check("the manifest records the binary, run, files and video source",
          manifest["binary"]["sha256"] and manifest["run"]["accepted"] == "000"
          and manifest["video"]["source_glb_sha256"] == manifest["files"]["glb"]["sha256"]
          and {"glb", "video", "contact_sheet", "recipe", "sidecar"} <= set(manifest["files"]), manifest)
    code, out = call("finish", run, "--out", tmp / "delivery", "--bin", fake)
    check("an existing delivery is never overwritten", code == 1 and "never overwritten" in out["error"], out)
    code, out = call("verify", tmp / "delivery")
    check("verify accepts an unchanged delivery", code == 0 and out["ok"], out)
    with open(tmp / "delivery/beagle.glb", "ab") as f:
        f.write(b"x")
    code, out = call("verify", tmp / "delivery")
    check("verify detects a changed file", code == 1 and any("beagle.glb" in p for p in out["problems"]), out)


def comparisons(tmp):
    exe = rust_fixture.binary()
    if exe is None:
        print(f"skip GLB comparison checks: set {rust.BIN_ENV} to a globberator-rs binary to run them")
        return
    dense, game = rust_fixture.build(exe, tmp / "asset")
    report = glb_compare.compare(dense, dense, samples=40)
    check("a GLB matches itself", report["ok"], report["differences"])
    report = glb_compare.rig_check(game, dense)
    check("the dense and game builds share a rig", report["ok"], report["differences"])

    g = Glb(dense)
    doc = json.loads(json.dumps(g.json))
    doc["animations"][0]["extras"]["globberator"]["loop"] = False
    renamed = next(n for n in doc["nodes"] if n.get("name") == "head")
    renamed["name"] = "head_renamed"
    write_glb(doc, g.bin, tmp / "tampered.glb")
    report = glb_compare.compare(dense, tmp / "tampered.glb", samples=10)
    check("a renamed joint and changed clip extras are reported",
          {"joints", "clip_extras"} <= set(report["differences"]), report["differences"])
    report = glb_compare.rig_check(game, tmp / "tampered.glb", samples=10)
    check("the rig check refuses a mismatched dense build", not report["ok"] and "joints" in report["differences"])

    import numpy as np
    doc = json.loads(json.dumps(g.json))
    raw = bytearray(g.bin)
    for index in sorted({s["input"] for s in doc["animations"][0]["samplers"]}):
        times = doc["accessors"][index]
        times["max"] = [m * 0.9 for m in times["max"]]
        start = doc["bufferViews"][times["bufferView"]].get("byteOffset", 0) + times.get("byteOffset", 0)
        end = start + 4 * times["count"]
        raw[start:end] = (np.frombuffer(bytes(raw[start:end]), np.float32) * np.float32(0.9)).tobytes()
    write_glb(doc, bytes(raw), tmp / "retimed.glb")
    report = glb_compare.compare(dense, tmp / "retimed.glb", samples=20)
    check("retimed keys are reported", {"clip_durations", "joint_motion"} <= set(report["differences"]),
          report["differences"])


with tempfile.TemporaryDirectory() as d:
    tmp = Path(d).resolve()
    launcher(tmp)
    comparisons(tmp)
print(f"{len(failures)} failed" if failures else "all passed")
sys.exit(1 if failures else 0)
