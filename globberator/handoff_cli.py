"""Blender-specific handoff and additive-control baking."""
import argparse
import hashlib
import importlib.util
import json
import math
from pathlib import Path, PureWindowsPath
import shutil
import subprocess
import sys

from . import glb_import

ROOT = Path(__file__).resolve().parents[1]


def engine_path(explicit=None):
    """Resolve a compiled executable without invoking a build or guessing a target directory."""
    candidate = str(explicit.expanduser().resolve()) if explicit else "globberator"
    engine = shutil.which(candidate)
    if not engine:
        raise glb_import.Failure(
            f"Compiled Globberator executable not found: {candidate}. "
            "Put globberator on PATH or pass --engine /path/to/globberator. "
            "From a source checkout, build once with cargo build --locked --release "
            "--manifest-path rust/Cargo.toml -p gb-cli."
        )
    return Path(engine).resolve()


# The keep options in Rust are a canonical argv list, not a command line.
# Dense editing preserves the kept rig/pose/geometry inputs, not game LODs or maps.
_PRESERVE_FLAGS = {"--no-anim"}
_PRESERVE_VALUES = {"--voxel", "--smoothing", "--clips", "--sculpt"}
_DENSE_FLAGS = {"--dense"}
_GAME_VALUES = {"--lods", "--texture", "--ao-rays"}


def delivery_options(options):
    if not isinstance(options, list) or not all(isinstance(x, str) for x in options):
        raise glb_import.Failure("delivery options must be a list of argument strings")
    keep, omit, seen = [], [], set()
    i = 0
    while i < len(options):
        key = options[i]
        if key in seen:
            raise glb_import.Failure(f"Repeated delivery option: {key}")
        seen.add(key)
        if key == "--root-motion":
            raise glb_import.Failure(
                "Delivery uses the removed --root-motion automatic gait option. "
                "Use the original compatible Globberator checkout and engine for this delivery, "
                "or author explicit motion.clips.NAME.rootMotion and create a new kept delivery."
            )
        if key in _PRESERVE_FLAGS | _DENSE_FLAGS:
            tokens = [key]
        elif key in _PRESERVE_VALUES | _GAME_VALUES:
            if i + 1 == len(options) or not options[i + 1] or options[i + 1].startswith("--"):
                raise glb_import.Failure(f"Missing delivery option value: {key}")
            i += 1
            tokens = [key, options[i]]
        else:
            raise glb_import.Failure(f"Unknown delivery option: {key}")
        if any("\x00" in token for token in tokens):
            raise glb_import.Failure("Invalid delivery option")
        if key in {"--voxel", "--smoothing", "--texture", "--ao-rays", "--lods"}:
            try:
                if key == "--lods":
                    valid = all(int(n) >= 0 for n in tokens[1].split(",") if n)
                else:
                    valid = math.isfinite(float(tokens[1]))
            except ValueError:
                valid = False
            if not valid:
                raise glb_import.Failure(f"Invalid delivery option value: {key}")
        if key == "--sculpt" and tokens[1] not in {"bounded", "dense", "off"}:
            raise glb_import.Failure("Invalid delivery --sculpt mode")
        (keep if key in _PRESERVE_FLAGS | _PRESERVE_VALUES else omit).extend(tokens)
        i += 1
    return keep, omit


def load_delivery(path):
    """Verify the existing v1 manifest's two authoritative files, without following a path outside it."""
    if not path.is_file():
        raise glb_import.Failure(f"Missing delivery manifest: {path}")
    path = path.resolve()
    raw = path.read_bytes()
    manifest = json.loads(raw)
    if (not isinstance(manifest, dict) or manifest.get("format") != "globberator.delivery"
            or type(manifest.get("version")) is not int or manifest["version"] != 1):
        raise glb_import.Failure("Expected a globberator.delivery version 1 manifest")
    files = manifest.get("files")
    if not isinstance(files, dict):
        raise glb_import.Failure("Delivery has no files map")
    members = {}
    for role in ("recipe", "glb"):
        entry = files.get(role)
        if not isinstance(entry, dict):
            raise glb_import.Failure(f"Delivery is missing files.{role}")
        name, digest = entry.get("file"), entry.get("sha256")
        if (not isinstance(name, str) or not name or name in (".", "..")
                or Path(name).name != name or PureWindowsPath(name).name != name
                or PureWindowsPath(name).drive or ":" in name or "\x00" in name):
            raise glb_import.Failure(f"Delivery files.{role} must name a file in the manifest folder")
        member = (path.parent / name).resolve()
        if member.parent != path.parent or not member.is_file():
            raise glb_import.Failure(f"Missing or outside-folder delivery files.{role}: {name}")
        if (not isinstance(digest, str) or len(digest) != 64
                or any(c not in "0123456789abcdef" for c in digest)):
            raise glb_import.Failure(f"Invalid SHA256 for delivery files.{role}")
        members[role] = (member, digest)
    if members["recipe"][0] == members["glb"][0]:
        raise glb_import.Failure("Delivery recipe and GLB must be different files")
    # Capture the recipe bytes that will actually be rebuilt. The rig reader
    # also checks the digest of the actual bytes loaded for comparison.
    recipe = members["recipe"][0].read_bytes()
    if hashlib.sha256(recipe).hexdigest() != members["recipe"][1]:
        raise glb_import.Failure("Delivery recipe SHA256 changed; use the exact kept delivery")
    if glb_import.sha256(members["glb"][0]) != members["glb"][1]:
        raise glb_import.Failure("Delivery GLB SHA256 changed; use the exact kept delivery")
    engine = manifest.get("engine")
    if (not isinstance(engine, str) or len(engine) != 64
            or any(c not in "0123456789abcdef" for c in engine)):
        raise glb_import.Failure("Delivery is missing its engine source digest")
    keep, omit = delivery_options(manifest.get("options"))
    info = {"manifest": str(path), "manifestSha256": hashlib.sha256(raw).hexdigest(),
            "id": manifest.get("id"), "engineSourceDigest": engine,
            "recipeSha256": members["recipe"][1], "glbSha256": members["glb"][1],
            "keptGlb": str(members["glb"][0]), "options": manifest["options"],
            "forwardedOptions": keep, "denseOrGameOptionsOmitted": omit}
    return recipe, members["glb"][0], info


def handoff(args):
    if (args.recipe is None) == (args.delivery is None):
        raise glb_import.Failure("Specify either a recipe or --delivery FILE, not both")
    if args.delivery and args.check_rig:
        raise glb_import.Failure("--delivery compares its own kept GLB; omit --check-rig")
    if args.recipe and not args.recipe.is_file():
        raise glb_import.Failure(f"Missing Rust recipe: {args.recipe}")
    delivery = load_delivery(args.delivery) if args.delivery else None

    if args.controls and (args.out / "controls.blend").exists():
        raise glb_import.Failure("Controls copy already exists. Choose a new handoff folder.")
    if args.out.exists():
        raise glb_import.Failure(f"{args.out} already exists. Choose a new handoff directory.")
    if args.fps <= 0:
        raise glb_import.Failure("FPS must be positive")
    if args.check_rig and not args.check_rig.is_file():
        raise glb_import.Failure(f"Missing rig: {args.check_rig}")
    engine = engine_path(args.engine)
    if importlib.util.find_spec("bpy") is None:
        blender = shutil.which("blender")
        if not blender:
            raise glb_import.Failure("Handoff requires Blender on PATH or Python with bpy")
        child = [blender, "-b", "--python-exit-code", "1", "-P", ROOT / "blender_tools.py",
                 "--", "handoff", *(["--delivery", args.delivery.resolve()] if delivery else [args.recipe.resolve()]),
                 "--out", args.out.resolve(),
                 "--engine", engine, "--fps", str(args.fps)]
        if args.controls:
            child.append("--controls")
        if args.check_rig:
            child.extend(["--check-rig", args.check_rig.resolve()])
        return subprocess.run(child).returncode

    out = args.out.resolve()
    out.mkdir(parents=True)
    recipe = out / "recipe.json"
    rig, info = args.check_rig, None
    if delivery:
        data, rig, info = delivery
        recipe.write_bytes(data)
        info["handoffExecutableSha256"] = glb_import.sha256(engine)
        info["handoffExecutable"] = str(engine)
        info["engineIdentity"] = "source digest and executable hash recorded separately; not comparable"
        (out / "handoff.json").write_text(json.dumps({"delivery": info}, indent=2) + "\n")
    else:
        shutil.copyfile(args.recipe, recipe)
    # The editable asset needs one skinned mesh. Keep game LODs in their own export.
    cmd = ["build", recipe, "--dense", "--name", "creature", "--out", out / "dense"]
    if info:
        cmd.extend(info["forwardedOptions"])
    run = subprocess.run([engine, *cmd], stdout=subprocess.PIPE, text=True)
    if run.returncode:
        return run.returncode
    summary = json.loads(run.stdout)
    validation = json.loads(Path(summary["report"]).read_text())["validation"]
    if validation["errors"] or summary.get("missingClips", []):
        raise glb_import.Failure(f"Invalid GLB or missing recipe clips ({validation['validator']}). See {summary['report']}")
    if info:
        result = glb_import.import_glb(summary["glb"], out / "edit", rig, args.fps, rig_sha256=info["glbSha256"])
        result["delivery"] = info
    else:
        result = glb_import.import_glb(summary["glb"], out / "edit", rig, args.fps)
    if args.controls:
        from . import handoff_controls
        result["controls"] = handoff_controls.create(summary["glb"], result["blend"], out / "controls.blend")
    print(json.dumps(dict(result, recipe=str(recipe), build=summary["report"], validation=validation), indent=2))
    return 0


def main(argv):
    parser = argparse.ArgumentParser(prog="python3 blender_tools.py", description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    bake = sub.add_parser("bake-controls", help="bake edited FK keys into a new deform-only .blend")
    bake.add_argument("scene", type=Path)
    bake.add_argument("--out", required=True, type=Path)
    edit = sub.add_parser("handoff", help="build dense clay and verify a Blender round trip")
    edit.add_argument("recipe", type=Path, nargs="?")
    edit.add_argument("--delivery", type=Path, help="use the exact kept delivery manifest and check its game GLB")
    edit.add_argument("--out", required=True, type=Path)
    edit.add_argument("--engine", type=Path, help="compiled globberator executable (default: find on PATH)")
    edit.add_argument("--fps", type=int, default=30)
    edit.add_argument("--controls", action="store_true", help="create a separate additive FK copy after verification")
    edit.add_argument("--check-rig", type=Path, help="compare the editable rig against a game GLB")
    try:
        args = parser.parse_args(argv)
        if args.command == "bake-controls":
            if not args.scene.is_file() or args.out.exists():
                raise ValueError("Use an existing controls scene and a new output path")
            if importlib.util.find_spec("bpy") is None:
                blender = shutil.which("blender")
                if not blender:
                    raise glb_import.Failure("Baking controls requires Blender on PATH or Python with bpy")
                return subprocess.run([blender, "-b", "--python-exit-code", "1", "-P", ROOT / "blender_tools.py",
                                       "--", "bake-controls", args.scene.resolve(), "--out", args.out.resolve()]).returncode
            from . import handoff_controls
            print(json.dumps(handoff_controls.bake(args.scene, args.out), indent=2))
            return 0
        return handoff(args)
    except (glb_import.Failure, OSError, ValueError, RuntimeError) as error:
        print(json.dumps({"ok": False, "error": str(error)}), file=sys.stderr)
        return 1
