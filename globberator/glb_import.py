"""`python3 blender_tools.py glb`: open a skinned GLB as an editable Blender scene, and compare GLBs.

    python3 blender_tools.py glb import SKINNED.glb --out DIR [--check-rig OTHER.glb] [--fps N]   editable Blender scene (needs Blender)
    python3 blender_tools.py glb compare SOURCE.glb RESULT.glb [--exact-mesh]                     content comparison of two GLBs
    python3 blender_tools.py glb verify  DIR                                                      re-hash an import folder

The Rust engine builds creatures (`globberator guide`); `python3 blender_tools.py handoff` uses this
import to open its output in Blender. Only `import` needs Blender. See
docs/glb-import.md.
"""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import shlex
import sys

MANIFEST = "import-manifest.json"


class Failure(Exception):
    """A clear, expected failure: printed as JSON with exit code 1."""


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def verify(folder):
    """Re-hash every file an import manifest lists."""
    folder = Path(folder)
    result = {"folder": str(folder.resolve()), "ok": True, "checked": [], "problems": []}
    path = folder / MANIFEST
    if not path.is_file():
        result["problems"].append(f"no {MANIFEST} in {folder}")
    else:
        manifest = json.loads(path.read_text())
        files = manifest.get("files", {})
        if not files or manifest.get("ok") is False:
            result["problems"].append("empty manifest or failed import")
        for role, entry in files.items():
            f = folder / entry["path"]
            if not f.resolve().is_relative_to(folder.resolve()):
                result["problems"].append(f"{role}: outside the import folder")
                continue
            result["checked"].append(entry["path"])
            if not f.is_file():
                result["problems"].append(f"{role}: {entry['path']} is missing")
            elif sha256(f) != entry["sha256"]:
                result["problems"].append(f"{role}: {entry['path']} changed")
    result["ok"] = not result["problems"]
    return result



def comparison_profile(normals):
    """The same explicit comparison settings used for the untouched import."""
    from . import glb_compare
    float_point = normals == "float_point"
    return {
        "normal_storage": normals,
        "normal_tolerance": glb_compare.TOLERANCE["normal"] if float_point else glb_compare.COMPRESSED_NORMAL,
        "allow_splits": not float_point,
        "compare_flags": ["--exact-mesh"] if float_point else ["--compressed-normals"],
    }

# ---------------------------------------------------------------- import

def _asset_name(path):
    """The file name without `.glb`, after checking the file holds one skinned mesh."""
    from .glb import Glb
    try:
        meshes = Glb(path).skinned_meshes()
    except Exception as e:  # not a readable GLB
        raise Failure(f"{path} is not a readable GLB: {e}")
    if len(meshes) != 1:
        raise Failure(f"{path} has {len(meshes)} skinned meshes; import needs exactly one "
                      "(a file with detail levels holds one per level)")
    return path.name[:-len(".glb")] if path.name.endswith(".glb") else path.name


def import_glb(src, out, rig=None, fps=None, *, rig_sha256=None):
    """Import a skinned GLB into Blender, save the scene, and prove an untouched round trip."""
    src, out = Path(src).resolve(), Path(out).resolve()
    if not src.is_file():
        raise Failure(f"{src} not found")
    if rig is not None and not Path(rig).is_file():
        raise Failure(f"{rig} not found")
    if out.exists():
        raise Failure(f"{out} already exists; choose a new folder for the import")
    name = _asset_name(src)
    if importlib.util.find_spec("bpy") is None:
        raise Failure("import needs Blender: run `blender -b --python-exit-code 1 -P blender_tools.py -- glb import ...` "
                      "or install the bpy module")
    from . import glb_import_blender
    source_info = {"source_glb": str(src), "source_glb_sha256": sha256(src)}
    if rig is not None:
        source_info.update(rig_glb=str(Path(rig).resolve()), rig_glb_sha256=rig_sha256 or sha256(rig))
    out.mkdir(parents=True, exist_ok=False)
    try:
        report = glb_import_blender.import_and_verify(src, rig, out, name, fps or 30, rig_sha256=rig_sha256)
    except Exception as error:
        # Blender and the GLB reader can raise different exception types for
        # malformed input. Preserve evidence for every failed import stage.
        report = {"format": "globberator.glb-import", "version": 1, "ok": False,
                  "stopped": str(error) or type(error).__name__, "exception": type(error).__name__}
        if (out / (name + ".blend")).is_file():
            report["blend"] = name + ".blend"
    if report.get("normals") is not None:
        report["comparison_profile"] = comparison_profile(report["normals"])
        # Give the exact runnable replay of this baseline, not a guess from
        # the Blender version used by some later edited scene.
        report["compare_command"] = shlex.join([
            "python3", "blender_tools.py", "glb", "compare",
            str(out / "source" / src.name), str(out / "roundtrip" / (name + ".glb")),
            *report["comparison_profile"]["compare_flags"],
        ])
    (out / "import.json").write_text(json.dumps(report, indent=2, sort_keys=True, default=str) + "\n", encoding="utf-8")
    src_dir = out / "source"
    src_dir.mkdir()
    files = {"source_glb": src_dir / src.name}
    shutil.copy2(src, files["source_glb"])
    if report.get("blend"):
        files["blend"] = out / report["blend"]
    if (out / "roundtrip").is_dir():
        files["roundtrip_glb"] = out / "roundtrip" / (name + ".glb")
    record = {k: {"path": str(v.relative_to(out)), "sha256": sha256(v)} for k, v in files.items() if v.is_file()}
    (out / MANIFEST).write_text(json.dumps(
        {"format": "globberator.glb-import-manifest", "version": 1,
         "source": source_info, "ok": report["ok"], "files": record}, indent=2) + "\n", encoding="utf-8")
    if not report["ok"]:
        raise Failure(report["stopped"] + f" (details in {out / 'import.json'})")
    return {"import": str(out), "blend": str(out / report["blend"]), "normals": report["normals"],
            "round_trip": "passed within comparison profile", "comparison_profile": report["comparison_profile"],
            "compare_command": report["compare_command"], "report": str(out / "import.json")}


# ---------------------------------------------------------------- command line

def build_parser():
    ap = argparse.ArgumentParser(prog="python3 blender_tools.py glb", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="glb_command", required=True)
    s = sub.add_parser("import", help="open a skinned GLB as an editable Blender scene (needs Blender)")
    s.add_argument("glb", help="GLB with one skinned mesh")
    s.add_argument("--out", required=True, help="new import folder; never overwritten")
    s.add_argument("--check-rig", dest="check_rig", help="another GLB of the same rig, to check joints and clips match before importing")
    s.add_argument("--fps", type=int, help="scene frame rate (default 30)")
    s = sub.add_parser("compare", help="compare two skinned GLBs by content")
    s.add_argument("source")
    s.add_argument("result")
    s.add_argument("--exact-mesh", action="store_true", help="allow no split vertices")
    s.add_argument("--compressed-normals", action="store_true", help="use the import profile for compressed corner normals (Blender 4.2–4.5); see import.json")
    s = sub.add_parser("verify", help="re-hash an import folder")
    s.add_argument("folder")
    return ap


def main(argv):
    a = build_parser().parse_args(argv)
    try:
        if a.glb_command == "verify":
            result = verify(a.folder)
        elif a.glb_command == "compare":
            from . import glb_compare
            tol = {"normal": glb_compare.COMPRESSED_NORMAL} if a.compressed_normals else None
            result = glb_compare.compare(a.source, a.result, allow_splits=not a.exact_mesh, tolerance=tol)
        else:
            result = import_glb(a.glb, a.out, a.check_rig, a.fps)
    except (Failure, RuntimeError, ValueError, OSError) as e:
        print(json.dumps({"ok": False, "error": str(e)}, indent=2))
        return 1
    print(json.dumps(result, indent=2, default=str))
    return 0 if result.get("ok", True) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
