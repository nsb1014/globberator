"""Self-contained named saves of editable inputs and selected outputs."""
import hashlib
import os
from pathlib import Path
import re
import shutil

from . import workspace_fs as fs


def fingerprint(path):
    with path.open("rb") as file:
        return os.fstat(file.fileno()).st_size, hashlib.file_digest(file, "sha256").hexdigest()


def work_role(path):
    if path == "work/recipe.json":
        return "recipe"
    if path == "work/credits.md":
        return "credits"
    return "reference" if path.startswith("work/references/") else "source"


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
            matches = [name for name in data["outputs"]
                       if fs.portable(name) and (folder / name).as_posix() in selected]
            if matches and "input_scene_sha256" in data:
                digests = data.get("output_sha256", {})
                if not isinstance(digests, dict) or any(
                        digests.get(name) != fingerprint(fs.checked(project, (folder / name).as_posix()))[1]
                        for name in matches):
                    if rel in selected:
                        raise fs.Problem("unverified_ship_output", rel)
                    continue
            if rel in selected or matches:
                selected.setdefault(rel, "evidence")
                if "runtime_archive" in data:
                    archive = data["runtime_archive"]
                    if not isinstance(archive, str) or not re.fullmatch(r"runtimes/[0-9a-f]{64}\.zip", archive):
                        raise fs.Problem("invalid_runtime_archive", rel)
                    if not fs.checked(project.parent.parent, archive).is_file():
                        raise fs.Problem("missing_runtime", archive)
                    selected[archive] = "evidence"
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
    dest = fs.checked(project, "saved/" + label)
    dest.mkdir()
    shutil.copytree(project / "work", dest / "work")
    roles = {path: work_role(path) for path in work}
    for path, role in selected.items():
        target = dest / path
        target.parent.mkdir(parents=True, exist_ok=True)
        if path.startswith("runtimes/"):
            source = fs.checked(project.parent.parent, path)
            try:
                os.link(source, target)
            except OSError:
                shutil.copy2(source, target)
        else:
            shutil.copy2(fs.checked(project, path), target)
        roles[path] = role
    inventory = []
    for path, role in sorted(roles.items()):
        size, sha = fingerprint(dest / path)
        inventory.append(dict(path=path, role=role, size=size, sha256=sha))
    # Only a completely written manifest marks the reserved label as complete.
    pending = dest / ".pending.json"
    fs.publish(pending, dict(format="globberator.revision", version=1, project=args.id,
                             label=label, files=inventory))
    pending.replace(dest / "revision.json")
    return dict(label=label, manifest=f"saved/{label}/revision.json")


def inspect(dest, verify, project_id=None, label=None):
    row = dict(integrity="unverified")
    try:
        if not (dest / "revision.json").exists():
            return dict(integrity="incomplete")
        record = fs.read_json(dest, "revision.json")
        if (record["format"] != "globberator.revision" or type(record["version"]) is not int
                or record["version"] != 1
                or (project_id is not None and record["project"] != project_id)
                or (label is not None and record["label"] != label)):
            raise fs.Problem("invalid_revision", "revision.json")
        fs.identifier(record["project"])
        fs.identifier(record["label"])
        files = record["files"]
        expected = {entry["path"]: (entry["size"], entry["sha256"]) for entry in files}
        if len(expected) != len(files) or not {"work/recipe.json", "work/credits.md"} <= expected.keys():
            raise fs.Problem("invalid_inventory", "revision.json")
        for entry in files:
            path = entry["path"]
            if not isinstance(path, str):
                raise fs.Problem("invalid_inventory_path", path)
            if path.startswith("work/"):
                roles = (work_role(path),)
            elif path.startswith("scratch/"):
                roles = ("evidence", "deliverable")
            elif re.fullmatch(r"runtimes/[0-9a-f]{64}\.zip", path):
                roles = ("evidence",)
            else:
                raise fs.Problem("invalid_inventory_path", path)
            if (entry["role"] not in roles or type(entry["size"]) is not int or entry["size"] < 0
                    or not re.fullmatch("[0-9a-f]{64}", entry["sha256"])):
                raise fs.Problem("invalid_inventory_entry", path)
        row["deliverables"] = [entry["path"] for entry in files if entry["role"] == "deliverable"]
        if verify:
            actual = {name: fingerprint(dest / name) for child in dest.iterdir()
                      if child.name != "revision.json" for name in fs.files(dest, child.name)}
            if expected != actual:
                raise fs.Problem("snapshot_difference", "revision.json")
            row["integrity"] = "verified"
    except (OSError, ValueError, TypeError, KeyError) as exc:
        row.update(integrity="mismatch", detail=str(exc))
    return row
