"""Record the invocation and runtime alongside its generated outputs."""
import hashlib
from itertools import chain
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from zipfile import ZipFile, ZIP_DEFLATED

from . import bl_info, workspace_fs as fs

ROOT = Path(__file__).resolve().parents[1]


def runtime():
    import bpy
    commit = dirty = None
    warning = None
    if (ROOT / ".git").exists():
        try:
            commit = subprocess.check_output(["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True).strip()
            dirty = bool(subprocess.check_output(["git", "-C", str(ROOT), "status", "--porcelain", "--untracked-files=all"]))
            if not dirty:
                branches = subprocess.check_output(
                    ["git", "-C", str(ROOT), "for-each-ref", "--count=1", "--format=%(refname)",
                     "--contains", commit, "refs/remotes/"], text=True)
                if not branches.strip():
                    warning = (f"No local remote-tracking branch contains framework commit {commit}. "
                               "Make the commit available to the recipient before handoff.")
        except (OSError, subprocess.CalledProcessError):
            pass  # Git metadata is optional for standalone recipe commands.
    elif (ROOT / "framework-revision.txt").is_file():
        commit = (ROOT / "framework-revision.txt").read_text().strip()
    info = dict(framework=".".join(map(str, bl_info["version"])), commit=commit, dirty=dirty,
                blender=bpy.app.version_string)
    if warning:
        info["warning"] = warning
    return info


def work_dir(recipe):
    path = Path(recipe).resolve()
    if (path.name == "recipe.json" and path.parent.name == "work"
            and (path.parent.parent / "project.json").is_file()
            and path.parents[2].name == "projects"
            and (path.parents[3] / ".globberator-workspace.json").is_file()):
        return path.parent


def input_hash(work):
    if not fs.checked(work, "src").is_dir():
        raise fs.Problem("missing_directory", "work/src", f"Restore the directory at {work / 'src'} before reviewing")
    names = chain(["recipe.json"], fs.files(work, "src"))
    return tree_hash(work, names)


def tree_hash(root, names):
    digest = hashlib.sha256()
    for name in names:
        with fs.checked(root, name).open("rb") as file:
            content = hashlib.file_digest(file, "sha256").digest()
        digest.update(name.encode() + b"\0" + content)
    return digest.hexdigest()


def archive_runtime(workspace):
    names = []
    for name in ("pf.py", "globberator", "library", "animation_library", "framework-revision.txt"):
        path = ROOT / name
        for file in path.rglob("*") if path.is_dir() else [path]:
            if file.is_file() and "__pycache__" not in file.parts and file.suffix != ".pyc":
                names.append(file.relative_to(ROOT).as_posix())
    names.sort()
    rel = f"runtimes/{tree_hash(ROOT, names)}.zip"
    target = fs.checked(workspace, rel)
    if target.is_file():
        return rel
    target.parent.mkdir(exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=target.parent, delete=False) as tmp:
        pending = Path(tmp.name)
    try:
        with ZipFile(pending, "w", ZIP_DEFLATED) as archive:
            for name in names:
                archive.write(ROOT / name, name)
        os.replace(pending, target)
    finally:
        pending.unlink(missing_ok=True)
    return rel


def write(args, stem, outputs, recipe_hash):
    work = work_dir(args.recipe)
    if work is None:
        return
    _write_record(args, stem, outputs, work, {"recipe_hash": recipe_hash})


def _write_record(args, stem, outputs, work, details):
    folder = Path(args.out)
    info = runtime()
    if info.get("warning"):
        print("warning:", info["warning"], file=sys.stderr)
    record = dict(command=args.argv, runtime=info, **details,
                  outputs=[Path(path).name for path in outputs])
    if info["dirty"] is not False:
        record["runtime_archive"] = archive_runtime(work.parents[2])
    from . import recipe
    recipe.save(record, str(folder / (stem + ".provenance.json")))


def ship_inputs(scene, source):
    """Capture a declared workspace source and the exact input scene before export."""
    source = Path(source).resolve(strict=True)
    if not source.is_file():
        raise ValueError("--source must be a file under a managed project's work/src/")
    for parent in source.parents:
        work = work_dir(parent / "recipe.json")
        if work is None:
            continue
        relative = source.relative_to(work).as_posix()
        if not relative.startswith("src/"):
            break
        if not fs.checked(work, relative).is_file():
            break
        with Path(scene).open("rb") as f:
            scene_sha = hashlib.file_digest(f, "sha256").hexdigest()
        return work, dict(input_scene=Path(scene).name, input_scene_sha256=scene_sha,
                          authoring_source="work/" + relative,
                          authoring_source_tree_sha256=tree_hash(work, fs.files(work, "src")))
    raise ValueError("--source must be a file under a managed project's work/src/")


def write_ship(args, stem, outputs, inputs):
    work, details = inputs
    digests = {}
    for path in map(Path, outputs):
        with path.open("rb") as stream:
            digests[path.name] = hashlib.file_digest(stream, "sha256").hexdigest()
    _write_record(args, stem, outputs, work, dict(details, output_sha256=digests))


def forget_ship_outputs(folder, stem, outputs):
    """A source-free export supersedes any earlier claim about these paths."""
    from . import recipe
    record_path = Path(folder) / (stem + ".provenance.json")
    if not record_path.is_file():
        return
    record = recipe.load(record_path)
    replaced = {Path(path).name for path in outputs}
    remaining = [name for name in record["outputs"] if name not in replaced]
    if len(remaining) == len(record["outputs"]):
        return
    if remaining:
        record["outputs"] = remaining
        if "output_sha256" in record:
            record["output_sha256"] = {name: record["output_sha256"][name] for name in remaining}
        recipe.save(record, record_path)
    else:
        record_path.unlink()
