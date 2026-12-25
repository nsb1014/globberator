"""Launch the engine built in this checkout. Blender is needed only for handoff."""
import argparse
import importlib.util
import json
from pathlib import Path
import shutil
import subprocess
import sys

from . import glb_import

ROOT = Path(__file__).resolve().parents[1]


def run_engine(argv, **options):
    # Cargo chooses the executable for this source tree and target, checking
    # freshness before launch. Keep stdout reserved for the engine protocol.
    cargo = shutil.which("cargo")
    if not cargo:
        raise glb_import.Failure("Install Rust with Cargo to use pf rust")
    return subprocess.run([cargo, "run", "--locked", "--release",
                           "--manifest-path", ROOT / "rust/Cargo.toml", "--bin", "globberator",
                           "--", *argv], **options)


def handoff(args, argv):
    if not args.recipe.is_file():
        raise glb_import.Failure(f"Missing Rust recipe: {args.recipe}")
    if args.controls and (args.out / "controls.blend").exists():
        raise glb_import.Failure("Controls copy already exists. Choose a new handoff folder.")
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
    cmd = ["build", recipe, "--dense", "--name", "creature", "--out", out / "dense"]
    run = run_engine(cmd, stdout=subprocess.PIPE, text=True)
    if run.returncode:
        return run.returncode
    summary = json.loads(run.stdout)
    validation = summary["validation"]
    if validation["errors"] or summary["missingClips"]:
        raise glb_import.Failure(f"Invalid GLB or missing recipe clips ({validation['validator']}). See {summary['report']}")
    result = glb_import.import_glb(summary["glb"], out / "edit", args.check_rig, args.fps)
    if args.controls:
        from . import handoff_controls
        result["controls"] = handoff_controls.create(summary["glb"], result["blend"], out / "controls.blend")
    print(json.dumps(dict(result, recipe=str(recipe), build=summary["report"], validation=validation), indent=2))
    return 0


def main(argv):
    parser = argparse.ArgumentParser(prog="pf rust", description=__doc__,
                                     epilog="Other commands go to the local binary. Use pf rust find WORDS for the tool for a problem, "
                                            "and pf rust help for its command list.")
    sub = parser.add_subparsers()
    bake = sub.add_parser("bake-controls", help="bake edited FK keys into a new deform-only .blend")
    bake.add_argument("scene", type=Path)
    bake.add_argument("--out", required=True, type=Path)
    edit = sub.add_parser("handoff", help="build dense clay and verify a Blender round trip")
    edit.add_argument("recipe", type=Path)
    edit.add_argument("--out", required=True, type=Path)
    edit.add_argument("--fps", type=int, default=30)
    edit.add_argument("--controls", action="store_true", help="create a separate additive FK copy after verification")
    edit.add_argument("--check-rig", type=Path, help="compare the editable rig against a game GLB")
    if not argv or argv[0] in ("--help", "-h"):
        parser.print_help()
        return 0
    try:
        if argv[0] == "bake-controls":
            args = parser.parse_args(argv)
            if not args.scene.is_file() or args.out.exists():
                raise ValueError("Use an existing controls scene and a new output path")
            if importlib.util.find_spec("bpy") is None:
                return subprocess.run(["blender", "-b", "--python-exit-code", "1", "-P", ROOT / "pf.py",
                                       "--", "rust", *argv]).returncode
            from . import handoff_controls
            print(json.dumps(handoff_controls.bake(args.scene, args.out), indent=2))
            return 0
        if argv[0] == "handoff":
            args = parser.parse_args(argv)
            return handoff(args, argv[1:])
        return run_engine(argv).returncode
    except (glb_import.Failure, OSError, ValueError, RuntimeError) as error:
        print(json.dumps({"ok": False, "error": str(error)}), file=sys.stderr)
        return 1
