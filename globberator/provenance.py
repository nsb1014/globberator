"""Record the invocation and runtime alongside its generated outputs."""
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
from zipfile import ZipFile, ZIP_DEFLATED

from . import bl_info, workspace_fs as fs

ROOT = Path(__file__).resolve().parents[1]


def runtime():
    import bpy
    commit = dirty = None
    if (ROOT / ".git").exists():
        try:
            commit = subprocess.check_output(["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True).strip()
            dirty = bool(subprocess.check_output(["git", "-C", str(ROOT), "status", "--porcelain"]))
        except (OSError, subprocess.CalledProcessError):
            pass  # Git metadata is optional for standalone recipe commands.
    elif (ROOT / "framework-revision.txt").is_file():
        commit = (ROOT / "framework-revision.txt").read_text().strip()
    return dict(framework=".".join(map(str, bl_info["version"])), commit=commit, dirty=dirty,
                blender=bpy.app.version_string)


def work_dir(recipe):
    path = Path(recipe).resolve()
    if (path.name == "recipe.json" and path.parent.name == "work"
            and (path.parent.parent / "project.json").is_file()):
        return path.parent


def input_hash(work):
    digest = hashlib.sha256()
    for name in fs.files(work.parent, "work"):
        with (work.parent / name).open("rb") as file:
            content = hashlib.file_digest(file, "sha256").digest()
        digest.update(name.encode() + b"\0" + content)
    return digest.hexdigest()


def archive_runtime(target):
    target = target.resolve()
    # Include the running launcher, modules and their data, including untracked parts.
    with tempfile.NamedTemporaryFile(dir=target.parent, delete=False) as tmp:
        pending = Path(tmp.name)
    try:
        with ZipFile(pending, "w", ZIP_DEFLATED) as archive:
            for name in ("pf.py", "globberator", "library", "animation_library", "framework-revision.txt"):
                path = ROOT / name
                for file in path.rglob("*") if path.is_dir() else [path]:
                    if file in (pending, target):
                        continue
                    if file.is_file() and "__pycache__" not in file.parts and file.suffix != ".pyc":
                        archive.write(file, file.relative_to(ROOT))
        os.replace(pending, target)
    finally:
        pending.unlink(missing_ok=True)


def write(args, stem, outputs, recipe_hash):
    folder = Path(args.out)
    record = dict(command=args.argv, runtime=runtime(), recipe_hash=recipe_hash,
                  outputs=[Path(path).name for path in outputs])
    if work_dir(args.recipe):
        archive = stem + ".runtime.zip"
        archive_runtime(folder / archive)
        record["archive"] = archive
    from . import recipe
    recipe.save(record, str(folder / (stem + ".provenance.json")))
