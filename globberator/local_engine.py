"""Launch the engine built in this checkout. Blender is needed only for handoff."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

from . import glb_import

ROOT = Path(__file__).resolve().parents[1]
ENGINE = ROOT / "rust" / "target" / "release" / ("globberator.exe" if os.name == "nt" else "globberator")


def handoff(args, argv):
    if not args.recipe.is_file():
        raise glb_import.Failure(f"Missing Rust recipe: {args.recipe}")
    if args.out.exists():
        raise glb_import.Failure(f"{args.out} already exists. Choose a new handoff directory.")
    if args.fps <= 0:
        raise glb_import.Failure("FPS must be positive")
    if args.check_rig and not args.check_rig.is_file():
        raise glb_import.Failure(f"Missing rig: {args.check_rig}")
    if importlib.util.find_spec("bpy") is None:
        blender = shutil.which("blender")
        if not blender:
            raise glb_import.Failure("Handoff requires Blender on PATH or Python with bpy")
        return subprocess.run([blender, "-b", "--python-exit-code", "1", "-P", ROOT / "pf.py",
                               "--", "rust", "handoff", *argv]).returncode

    out = args.out.resolve()
    out.mkdir(parents=True)
    recipe = out / "recipe.json"
    shutil.copyfile(args.recipe, recipe)
    # The editable asset needs one skinned mesh. Keep game LODs in their own export.
    cmd = [ENGINE, "build", recipe, "--dense", "--name", "creature", "--out", out / "dense"]
    run = subprocess.run(cmd, stdout=subprocess.PIPE, text=True)
    if run.returncode:
        return run.returncode
    summary = json.loads(run.stdout)
    if summary["validation"]["errors"] or summary["missingClips"]:
        raise glb_import.Failure(f"Invalid GLB or missing recipe clips. See {summary['report']}")
    result = glb_import.import_glb(summary["glb"], out / "edit", args.check_rig, args.fps)
    print(json.dumps(dict(result, recipe=str(recipe), build=summary["report"]), indent=2))
    return 0


def main(argv):
    parser = argparse.ArgumentParser(prog="pf rust", description=__doc__,
                                     epilog="Other commands go to the local binary. Use pf rust help for its command list.")
    sub = parser.add_subparsers()
    edit = sub.add_parser("handoff", help="build dense clay and verify a Blender round trip")
    edit.add_argument("recipe", type=Path)
    edit.add_argument("--out", required=True, type=Path)
    edit.add_argument("--fps", type=int, default=30)
    edit.add_argument("--check-rig", type=Path, help="compare the editable rig against a game GLB")
    if not argv or argv[0] in ("--help", "-h"):
        parser.print_help()
        return 0
    try:
        if argv[0] == "handoff":
            args = parser.parse_args(argv)
        if not ENGINE.is_file():
            raise glb_import.Failure("Build this checkout with cargo build --locked --release --manifest-path rust/Cargo.toml")
        if argv[0] == "handoff":
            return handoff(args, argv[1:])
        return subprocess.run([ENGINE, *argv]).returncode
    except (glb_import.Failure, OSError, ValueError, RuntimeError) as error:
        print(json.dumps({"ok": False, "error": str(error)}), file=sys.stderr)
        return 1
