"""`pf rust`: open a dense GLB from globberator-rs as an editable Blender scene, and compare GLBs.

    pf rust handoff DENSE.glb --out DIR [--game GAME.glb] [--fps N]   editable Blender scene (needs Blender)
    pf rust compare SOURCE.glb RESULT.glb [--exact-mesh]              content comparison of two GLBs
    pf rust verify  DIR                                               re-hash a handoff folder

Only files are read: nothing here runs or needs globberator-rs. Make the
dense GLB with `globberator build RECIPE --dense` in that repository. Only
`handoff` needs Blender. See docs/rust.md.
"""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import sys

MANIFEST = "handoff-manifest.json"


class Failure(Exception):
    """A clear, expected failure: printed as JSON with exit code 1."""


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def verify(folder):
    """Re-hash every file a handoff manifest lists."""
    folder = Path(folder)
    result = {"folder": str(folder.resolve()), "ok": True, "checked": [], "problems": []}
    path = folder / MANIFEST
    if not path.is_file():
        result["problems"].append(f"no {MANIFEST} in {folder}")
    else:
        for role, entry in json.loads(path.read_text()).get("files", {}).items():
            f = folder / entry["path"]
            result["checked"].append(entry["path"])
            if not f.is_file():
                result["problems"].append(f"{role}: {entry['path']} is missing")
            elif sha256(f) != entry["sha256"]:
                result["problems"].append(f"{role}: {entry['path']} changed")
    result["ok"] = not result["problems"]
    return result


# ---------------------------------------------------------------- handoff

def _dense_name(dense):
    """The creature name: the dense mesh's name, else the file name."""
    from .glb import Glb
    try:
        glb = Glb(dense)
        meshes = glb.skinned_meshes()
    except Exception as e:  # not a readable GLB
        raise Failure(f"{dense} is not a readable GLB: {e}")
    if len(meshes) != 1:
        raise Failure(f"{dense} has {len(meshes)} skinned meshes; a dense GLB has one "
                      "(make it with `globberator build RECIPE --dense`; game GLBs have detail levels)")
    if not glb.scene_extras().get("globberator"):
        raise Failure(f"{dense} has no globberator metadata in its scene extras; it was not made by globberator-rs")
    return Path(dense).name[:-len(".glb")] if str(dense).endswith(".glb") else Path(dense).name


def handoff(dense, out, game=None, fps=None):
    """Import a dense GLB into Blender, save the scene, and prove an untouched round trip."""
    dense, out = Path(dense).resolve(), Path(out).resolve()
    if not dense.is_file():
        raise Failure(f"{dense} not found")
    if game is not None and not Path(game).is_file():
        raise Failure(f"{game} not found")
    if out.exists():
        raise Failure(f"{out} already exists; choose a new folder for the handoff")
    name = _dense_name(dense)
    if importlib.util.find_spec("bpy") is None:
        raise Failure("the Blender handoff needs Blender: run `blender -b --python-exit-code 1 -P pf.py -- rust handoff ...` "
                      "or install the bpy module")
    from . import rust_handoff
    source_info = {"dense_glb": str(dense), "dense_glb_sha256": sha256(dense)}
    if game is not None:
        source_info.update(game_glb=str(Path(game).resolve()), game_glb_sha256=sha256(game))
    report = rust_handoff.handoff(dense, game, out, name, fps or 30, source_info)
    files = {}
    if out.is_dir():
        src_dir = out / "source"
        src_dir.mkdir()
        files["dense_glb"] = src_dir / dense.name
        shutil.copy2(dense, files["dense_glb"])
        sidecar = dense.with_name(name + ".asset.json")
        if sidecar.is_file():
            shutil.copy2(sidecar, src_dir / sidecar.name)
    if report.get("blend"):
        files["blend"] = out / report["blend"]
    if (out / "roundtrip").is_dir():
        files["roundtrip_glb"] = out / "roundtrip" / (name + ".glb")
    record = {k: {"path": str(v.relative_to(out)), "sha256": sha256(v)} for k, v in files.items() if v.is_file()}
    (out / MANIFEST).write_text(json.dumps(
        {"format": "globberator.rust-handoff-manifest", "version": 2,
         "source": source_info, "ok": report["ok"], "files": record}, indent=2) + "\n", encoding="utf-8")
    if not report["ok"]:
        raise Failure(report["stopped"] + f" (details in {out / 'handoff.json'})")
    return {"handoff": str(out), "blend": str(out / report["blend"]), "normals": report["normals"],
            "round_trip": "unchanged", "report": str(out / "handoff.json")}


# ---------------------------------------------------------------- command line

def build_parser():
    ap = argparse.ArgumentParser(prog="pf rust", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="rust_command", required=True)
    s = sub.add_parser("handoff", help="open a dense GLB as an editable Blender scene (needs Blender)")
    s.add_argument("dense", help="dense GLB from `globberator build RECIPE --dense`")
    s.add_argument("--out", required=True, help="new handoff folder; never overwritten")
    s.add_argument("--game", help="the game GLB from the same recipe, to check the rig matches before importing")
    s.add_argument("--fps", type=int, help="scene frame rate (default 30)")
    s = sub.add_parser("compare", help="compare two skinned GLBs by content")
    s.add_argument("source")
    s.add_argument("result")
    s.add_argument("--exact-mesh", action="store_true", help="allow no split vertices")
    s.add_argument("--compressed-normals", action="store_true", help="normal tolerance for Blender before 5.0")
    s = sub.add_parser("verify", help="re-hash a handoff folder")
    s.add_argument("folder")
    return ap


def main(argv):
    a = build_parser().parse_args(argv)
    try:
        if a.rust_command == "verify":
            result = verify(a.folder)
        elif a.rust_command == "compare":
            from . import glb_compare
            tol = {"normal": glb_compare.COMPRESSED_NORMAL} if a.compressed_normals else None
            result = glb_compare.compare(a.source, a.result, allow_splits=not a.exact_mesh, tolerance=tol)
        else:
            result = handoff(a.dense, a.out, a.game, a.fps)
    except Failure as e:
        print(json.dumps({"ok": False, "error": str(e)}, indent=2))
        return 1
    print(json.dumps(result, indent=2, default=str))
    return 0 if result.get("ok", True) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
