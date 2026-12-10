"""`pf rust`: drive a local globberator-rs binary and package its output. Works without Blender.

    pf rust check   [--bin BIN] [--checkout DIR]          preflight: binary, its commands, ffmpeg
    pf rust finish  RUN --out DIR [--bin BIN] [...]        run finish -> delivery folder with hashes
    pf rust verify  DIR                                    re-hash a delivery or handoff folder
    pf rust compare SOURCE.glb RESULT.glb [--exact-mesh]   content comparison of two GLBs
    pf rust handoff DELIVERY --out DIR [--bin BIN]         Rust -> editable Blender scene (needs Blender)

The binary comes from --bin or GLOBBERATOR_RS_BIN. Nothing is downloaded and
there is no fallback to the Blender builder. See docs/rust.md.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

BIN_ENV = "GLOBBERATOR_RS_BIN"
DELIVERY = "delivery.json"
REQUIRED_HELP = ("run finish", "run candidate", "build RECIPE.json", "--dense", "video ")
HUMAN_GATE = ("Show the person review.mp4 and contact_sheet.png with the brief and references; "
              "they approve the asset or send it back.")


class Failure(Exception):
    """A clear, expected failure: printed as JSON with exit code 1."""


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


# ---------------------------------------------------------------- preflight

def resolve_binary(path):
    path = path or os.environ.get(BIN_ENV)
    if not path:
        raise Failure(f"no Rust binary: pass --bin PATH or set {BIN_ENV} "
                      "(build it with `cargo build --release` in a globberator-rs checkout)")
    p = Path(path).expanduser().resolve()
    if not p.is_file() or not os.access(p, os.X_OK):
        raise Failure(f"Rust binary not found or not executable: {p}")
    return p


def resolve_ffmpeg():
    exe = os.environ.get("FFMPEG") or shutil.which("ffmpeg")
    if not exe:
        raise Failure("ffmpeg not found: the Rust review MP4 needs ffmpeg on PATH or FFMPEG set")
    try:
        subprocess.run([exe, "-version"], capture_output=True, check=True, timeout=30)
    except (OSError, subprocess.SubprocessError) as e:
        raise Failure(f"ffmpeg at {exe} does not run: {e}")
    return exe


def checkout_commit(checkout):
    if not checkout:
        return None
    def git(*args):
        return subprocess.run(["git", "-C", str(checkout), *args], capture_output=True, text=True, check=True).stdout
    try:
        return {"path": str(Path(checkout).resolve()), "commit": git("rev-parse", "HEAD").strip(),
                "dirty": bool(git("status", "--porcelain", "--untracked-files=no").strip())}
    except (OSError, subprocess.CalledProcessError) as e:
        raise Failure(f"cannot read the commit of {checkout}: {e}")


def preflight(binary=None, checkout=None, need_ffmpeg=True):
    exe = resolve_binary(binary)
    try:
        out = subprocess.run([str(exe), "help"], capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.SubprocessError) as e:
        raise Failure(f"Rust binary {exe} does not run: {e}")
    text = out.stdout + out.stderr
    missing = [c.strip() for c in REQUIRED_HELP if c not in text]
    if out.returncode != 0 or missing:
        raise Failure(f"{exe} is not a compatible globberator-rs binary; its help lacks: {', '.join(missing) or 'a zero exit'}")
    info = {"binary": {"path": str(exe), "sha256": sha256(exe)}}
    commit = checkout_commit(checkout)
    if commit:
        info["binary"]["checkout"] = commit
    if need_ffmpeg:
        info["ffmpeg"] = resolve_ffmpeg()
    return info


def call(exe, *args, timeout=3600):
    """Run the Rust binary; return its JSON output or raise Failure with its message."""
    try:
        out = subprocess.run([str(exe), *map(str, args)], capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        raise Failure(f"`{' '.join(map(str, args))}` timed out after {timeout} s")
    if out.returncode != 0:
        message = (out.stderr or out.stdout).strip().splitlines()
        raise Failure(f"`globberator {' '.join(map(str, args))}` failed: {message[-1] if message else out.returncode}")
    try:
        return json.loads(out.stdout)
    except json.JSONDecodeError:
        raise Failure(f"`globberator {' '.join(map(str, args))}` did not print JSON")


# ---------------------------------------------------------------- delivery

def _probe_video(path):
    probe = shutil.which("ffprobe")
    if not probe:
        return None
    out = subprocess.run([probe, "-v", "error", "-count_frames", "-select_streams", "v:0", "-show_entries",
                          "stream=nb_read_frames,width,height:format=duration", "-of", "json", str(path)],
                         capture_output=True, text=True)
    if out.returncode != 0:
        raise Failure(f"review video {path} does not decode: {out.stderr.strip()}")
    data = json.loads(out.stdout)
    stream = (data.get("streams") or [{}])[0]
    return {"frames": int(stream.get("nb_read_frames", 0)), "width": stream.get("width"),
            "height": stream.get("height"), "seconds": float(data.get("format", {}).get("duration", 0))}


def finish(run, out, binary=None, checkout=None, texture=None, seconds=None):
    """`globberator run finish RUN`, then copy the accepted deliverables into a new folder `out`."""
    run, out = Path(run).resolve(), Path(out).resolve()
    if out.exists():
        raise Failure(f"{out} already exists; a delivery is never overwritten. Choose a new folder.")
    if not out.parent.is_dir():
        raise Failure(f"parent folder {out.parent} does not exist")
    if not (run / "run.json").is_file():
        raise Failure(f"{run} is not a Rust run (no run.json); start one with `globberator run init`")
    info = preflight(binary, checkout)
    exe = info["binary"]["path"]
    args = ["run", "finish", run]
    if texture:
        args += ["--texture", texture]
    if seconds:
        args += ["--seconds", seconds]
    summary = call(exe, *args)
    build = summary.get("build", {})
    if not build.get("gates", {}).get("pass"):
        raise Failure("the Rust hard gates failed: " + ", ".join(map(str, build.get("gates", {}).get("failed", []))))
    clips = list(build.get("clips", {}))
    video = summary.get("video") or {}
    if clips and not video.get("video"):
        raise Failure("run finish produced no review video for an animated asset")

    glb = Path(build["glb"])
    stem = glb.name[:-len(".glb")]
    files = {"glb": glb, "sidecar": glb.with_name(stem + ".asset.json"), "report": Path(build["report"]),
             "contact_sheet": Path(summary["contactSheet"]), "summary": glb.with_name("summary.json"),
             "recipe": Path(summary["recipe"]), "run_state": run / "run.json"}
    if video.get("video"):
        files["video"] = Path(video["video"])
    names = {"recipe": "recipe.json", "run_state": "run.json"}
    staging = Path(tempfile.mkdtemp(prefix="." + out.name + ".partial-", dir=out.parent))
    try:
        record = {}
        for role, src in files.items():
            if not src.is_file():
                raise Failure(f"run finish did not write {src}")
            dst = staging / names.get(role, src.name)
            shutil.copy2(src, dst)
            record[role] = {"path": dst.name, "sha256": sha256(dst), "bytes": dst.stat().st_size}
        state = json.loads((run / "run.json").read_text())
        manifest = {
            "format": "globberator.rust-delivery", "version": 1, "pathway": "rust",
            "name": stem, **info, "run": {"path": str(run), "accepted": state.get("accepted")},
            "brief": summary.get("brief"), "references": summary.get("references"),
            "clips": clips, "gates": build.get("gates"), "files": record,
            "video": None if "video" not in files else {
                "source_glb_sha256": record["glb"]["sha256"], "clips": video.get("clips"),
                "frames": video.get("frames"), "decoded": _probe_video(staging / record["video"]["path"])},
            "human_gate": HUMAN_GATE,
        }
        decoded = (manifest["video"] or {}).get("decoded")
        if decoded and video.get("frames") and decoded["frames"] != video["frames"]:
            raise Failure(f"review video has {decoded['frames']} frames; run finish reported {video['frames']}")
        (staging / DELIVERY).write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        os.rename(staging, out)
    except BaseException:
        shutil.rmtree(staging, ignore_errors=True)
        raise
    return {"delivery": str(out), "glb": str(out / record["glb"]["path"]),
            "video": str(out / record["video"]["path"]) if "video" in record else None,
            "contact_sheet": str(out / record["contact_sheet"]["path"]), "human_gate": HUMAN_GATE}


def verify(folder):
    """Re-hash every file a delivery.json or handoff manifest lists."""
    folder = Path(folder)
    result = {"folder": str(folder.resolve()), "ok": True, "checked": [], "problems": []}
    found = False
    for manifest_name in (DELIVERY, "handoff-manifest.json"):
        path = folder / manifest_name
        if not path.is_file():
            continue
        found = True
        manifest = json.loads(path.read_text())
        for role, entry in manifest.get("files", {}).items():
            f = folder / entry["path"]
            result["checked"].append(entry["path"])
            if not f.is_file():
                result["problems"].append(f"{role}: {entry['path']} is missing")
            elif sha256(f) != entry["sha256"]:
                result["problems"].append(f"{role}: {entry['path']} changed")
    if not found:
        result["problems"].append(f"no {DELIVERY} or handoff-manifest.json in {folder}")
    result["ok"] = not result["problems"]
    return result


# ---------------------------------------------------------------- handoff

def handoff(delivery, out, binary=None, fps=None):
    """Dense rebuild of a delivery's recipe with the same binary, then the Blender import and round trip."""
    delivery, out = Path(delivery).resolve(), Path(out).resolve()
    manifest_path = delivery / DELIVERY
    if not manifest_path.is_file():
        raise Failure(f"{delivery} is not a Rust delivery (no {DELIVERY}); make one with `pf rust finish`")
    check = verify(delivery)
    if not check["ok"]:
        raise Failure("the delivery changed since it was written: " + "; ".join(check["problems"]))
    if out.exists():
        raise Failure(f"{out} already exists; choose a new folder for the handoff")
    manifest = json.loads(manifest_path.read_text())
    info = preflight(binary or manifest["binary"]["path"], need_ffmpeg=False)
    if info["binary"]["sha256"] != manifest["binary"]["sha256"]:
        raise Failure("this Rust binary is not the one that built the delivery; pass --bin with the recorded build "
                      f"(sha256 {manifest['binary']['sha256'][:12]}...)")
    if importlib.util.find_spec("bpy") is None:
        raise Failure("the Blender handoff needs Blender: run `blender -b --python-exit-code 1 -P pf.py -- rust handoff ...` "
                      "or install the bpy module")
    from . import rust_handoff
    recipe = delivery / manifest["files"]["recipe"]["path"]
    game = delivery / manifest["files"]["glb"]["path"]
    if fps is None:
        fps = json.loads(recipe.read_text()).get("motion", {}).get("fps", 30)
    with tempfile.TemporaryDirectory() as tmp:
        built = call(info["binary"]["path"], "build", recipe, "--dense", "--out", tmp)
        dense_tmp = Path(built["glb"])
        source_info = {"delivery": str(delivery), "game_glb_sha256": manifest["files"]["glb"]["sha256"],
                       "dense_glb_sha256": sha256(dense_tmp), "binary_sha256": info["binary"]["sha256"]}
        report = rust_handoff.handoff(dense_tmp, game, out, manifest["name"], fps, source_info)
        if out.is_dir():
            src_dir = out / "source"
            src_dir.mkdir()
            dense = src_dir / dense_tmp.name
            shutil.copy2(dense_tmp, dense)
            sidecar = dense_tmp.with_name(dense_tmp.name[:-len(".glb")] + ".asset.json")
            if sidecar.is_file():
                shutil.copy2(sidecar, src_dir / sidecar.name)
    files = {"dense_glb": out / "source" / dense_tmp.name}
    if report.get("blend"):
        files["blend"] = out / report["blend"]
    if (out / "roundtrip").is_dir():
        files["roundtrip_glb"] = out / "roundtrip" / (manifest["name"] + ".glb")
    record = {k: {"path": str(v.relative_to(out)), "sha256": sha256(v)} for k, v in files.items() if v.is_file()}
    (out / "handoff-manifest.json").write_text(json.dumps(
        {"format": "globberator.rust-handoff-manifest", "version": 1, "delivery": str(delivery),
         "source": source_info, "ok": report["ok"], "files": record}, indent=2) + "\n", encoding="utf-8")
    if not report["ok"]:
        raise Failure(report["stopped"] + f" (details in {out / 'handoff.json'})")
    return {"handoff": str(out), "blend": str(out / report["blend"]), "normals": report["normals"],
            "round_trip": "unchanged", "report": str(out / "handoff.json")}


# ---------------------------------------------------------------- command line

def build_parser():
    ap = argparse.ArgumentParser(prog="pf rust", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="rust_command", required=True)
    s = sub.add_parser("check", help="check the Rust binary and ffmpeg")
    s.add_argument("--bin")
    s.add_argument("--checkout", help="globberator-rs checkout the binary was built from, to record its commit")
    s = sub.add_parser("finish", help="finish a Rust run and write a delivery folder")
    s.add_argument("run", help="Rust run folder (from `globberator run init`)")
    s.add_argument("--out", required=True, help="new delivery folder; never overwritten")
    s.add_argument("--bin")
    s.add_argument("--checkout")
    s.add_argument("--texture", help="passed to run finish")
    s.add_argument("--seconds", help="seconds per clip in the review video, passed to run finish")
    s = sub.add_parser("verify", help="re-hash a delivery or handoff folder")
    s.add_argument("folder")
    s = sub.add_parser("compare", help="compare two skinned GLBs by content")
    s.add_argument("source")
    s.add_argument("result")
    s.add_argument("--exact-mesh", action="store_true", help="allow no split vertices")
    s.add_argument("--compressed-normals", action="store_true", help="normal tolerance for Blender before 5.0")
    s = sub.add_parser("handoff", help="open a delivery as an editable Blender scene (needs Blender)")
    s.add_argument("delivery")
    s.add_argument("--out", required=True)
    s.add_argument("--bin", help="defaults to the binary recorded in the delivery")
    s.add_argument("--fps", type=int, help="scene frame rate; defaults to the recipe's motion fps (30)")
    return ap


def main(argv):
    a = build_parser().parse_args(argv)
    try:
        if a.rust_command == "check":
            result = preflight(a.bin, a.checkout)
        elif a.rust_command == "finish":
            result = finish(a.run, a.out, a.bin, a.checkout, a.texture, a.seconds)
        elif a.rust_command == "verify":
            result = verify(a.folder)
        elif a.rust_command == "compare":
            from . import glb_compare
            tol = {"normal": glb_compare.COMPRESSED_NORMAL} if a.compressed_normals else None
            result = glb_compare.compare(a.source, a.result, allow_splits=not a.exact_mesh, tolerance=tol)
        else:
            result = handoff(a.delivery, a.out, a.bin, a.fps)
    except Failure as e:
        print(json.dumps({"ok": False, "error": str(e)}, indent=2))
        return 1
    print(json.dumps(result, indent=2, default=str))
    return 0 if result.get("ok", True) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
