"""Tag editable inputs in Git and keep selected large outputs alongside the handoff."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from . import workspace_fs as fs


def git(project, *args, **kwargs):
    cmd = ["git", "-C", str(project), "-c", "core.hooksPath=" + os.devnull,
           "-c", "user.name=Globberator", "-c", "user.email=workspace@localhost", *args]
    result = subprocess.run(cmd, capture_output=True, **kwargs)
    if result.returncode:
        raise ValueError(result.stderr.decode(errors="replace").strip())
    return result.stdout


def init_git(project):
    if not (project / ".git").exists():
        git(project, "init", "--quiet")


def blob(project, path, store=False):
    return git(project, "hash-object", *(["-w"] if store else []),
               "--no-filters", "--", str(path)).decode().strip()


def tag(project, dest, paths, label):
    # A private index leaves the author's branch, staging area and identity alone.
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(os.environ, GIT_INDEX_FILE=str(Path(tmp) / "index"))
        entries = bytearray()
        for path in paths:
            file = dest / path
            mode = "100755" if file.stat().st_mode & 0o111 else "100644"
            entries.extend(f"{mode} {blob(project, file, True)}\t{path}\0".encode())
        git(project, "update-index", "-z", "--index-info", input=entries, env=env)
        tree = git(project, "write-tree", env=env).strip().decode()
        commit = git(project, "commit-tree", tree, "-m", label).strip().decode()
        git(project, "update-ref", "refs/tags/" + label, commit, "0" * len(commit))


def selections(project, args):
    selected = {}
    for role, paths in (("deliverable", args.deliverable), ("evidence", args.evidence)):
        for path in paths:
            if not path.startswith("scratch/"):
                raise fs.Problem("invalid_selection", path)
            for name in fs.files(project, path):
                if name in selected and selected[name] != role:
                    raise fs.Problem("conflicting_roles", name)
                selected[name] = role
    # Records identify the outputs from their own invocation, even in a shared folder.
    for folder in {Path(name).parent for name in selected}:
        for record in (project / folder).glob("*.provenance.json"):
            rel = record.relative_to(project).as_posix()
            data = fs.read_json(project, rel)
            if not isinstance(data, dict) or not isinstance(data.get("outputs"), list):
                raise fs.Problem("invalid_provenance", rel)
            if any(fs.portable(name) and (folder / name).as_posix() in selected for name in data["outputs"]):
                selected.setdefault(rel, "evidence")
                if data.get("archive"):
                    if not fs.portable(data["archive"]):
                        raise fs.Problem("invalid_provenance", rel)
                    archive = (folder / data["archive"]).as_posix()
                    if not fs.checked(project, archive).is_file():
                        raise fs.Problem("missing_runtime", archive)
                    selected.setdefault(archive, "evidence")
    return selected


def save(project, args):
    label = fs.identifier(args.label)
    work = list(fs.files(project, "work"))
    for name in ("work/recipe.json", "work/credits.md"):
        if name not in work:
            raise fs.Problem("missing_input", name)
    for name in ("work/references", "work/src"):
        if not fs.checked(project, name).is_dir():
            raise fs.Problem("missing_input", name)
    selected = selections(project, args)
    init_git(project)  # Also upgrades projects created before Git-backed saves.
    dest = fs.checked(project, "saved/" + label)
    dest.mkdir()
    shutil.copytree(project / "work", dest / "work")
    outputs = []
    for path, role in sorted(selected.items()):
        target = dest / path
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(project / path, target)
        outputs.append(dict(path=path, role=role, blob=blob(project, target)))
    fs.publish(dest / "revision.json", dict(format="globberator.revision", version=2,
                                            project=args.id, label=label, files=outputs))
    tag(project, dest, [*work, "revision.json"], label)
    return dict(label=label, manifest=f"saved/{label}/revision.json")


def inspect(project, label, verify):
    manifest = f"saved/{label}/revision.json"
    row = dict(label=label, integrity="unverified", manifest=manifest)
    try:
        dest = fs.checked(project, "saved/" + fs.identifier(label))
        record = fs.read_json(dest, "revision.json")
        if (record["format"] != "globberator.revision" or record["version"] not in (1, 2)
                or record["project"] != project.name or record["label"] != label):
            raise fs.Problem("invalid_revision", manifest)
        files = record["files"]
        row["deliverables"] = [f["path"] for f in files if f["role"] == "deliverable"]
        tagged = (project / ".git").exists() and git(project, "tag", "--list", label).strip()
        if tagged or record["version"] == 2:
            ref = "refs/tags/" + label
            if not tagged:
                row["integrity"] = "incomplete"
                return row
            if verify:
                expected = {f["path"]: f["blob"] for f in files}
                for entry in git(project, "ls-tree", "-rz", ref).split(b"\0"):
                    if entry:
                        metadata, name = entry.split(b"\t", 1)
                        expected[name.decode()] = metadata.split()[2].decode()
                actual = {path: blob(project, dest / path) for path in snapshot_files(dest)}
                if expected != actual:
                    raise fs.Problem("snapshot_difference", manifest)
                # Read the stored Git objects as well as checking the handoff copies.
                git(project, "fsck", "--no-dangling", ref)
        elif verify:
            row["provenance"] = record.get("provenance")
            expected = {f["path"]: (f["size"], f["sha256"]) for f in files}
            actual = {}
            for path in snapshot_files(dest):
                if path != "revision.json":
                    with (dest / path).open("rb") as file:
                        actual[path] = (os.fstat(file.fileno()).st_size, hashlib.file_digest(file, "sha256").hexdigest())
            if actual != expected:
                raise fs.Problem("snapshot_difference", manifest)
        if verify:
            row["integrity"] = "verified"
    except FileNotFoundError:
        row["integrity"] = "incomplete"
    except (OSError, ValueError, TypeError, KeyError) as exc:
        row.update(integrity="mismatch", detail=str(exc))
    return row


def snapshot_files(dest):
    for path in dest.iterdir():
        yield from fs.files(dest, path.name)
