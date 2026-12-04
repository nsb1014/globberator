"""Named snapshots of editable inputs and explicitly selected evidence."""
import os
import re

from . import workspace_fs as fs


def provenance(record):
    if (not isinstance(record, dict) or set(record) != {"commands", "runtime", "limitations"}
            or not isinstance(record["runtime"], str) or not record["runtime"].strip()):
        raise fs.Problem("invalid_provenance", "runtime")
    for key in ("commands", "limitations"):
        strings = record[key]
        if not isinstance(strings, list) or not all(isinstance(s, str) and s.strip() for s in strings):
            raise fs.Problem("invalid_provenance", key)
    if not record["commands"]:
        raise fs.Problem("invalid_provenance", "commands")
    return record


def role_for(path):
    if path == "work/recipe.json":
        return "recipe"
    if path == "work/credits.md":
        return "credits"
    return "reference" if path.startswith("work/references/") else "source"


def ensure_dirs(fd, parts):
    for index, name in enumerate(parts):
        with fs.directory(fd, parts[:index]) as parent:
            try:
                fs.reserve(parent, name)
            except FileExistsError:
                with fs.directory(parent, [name]):
                    pass


def save(project, saved, args, runtime):
    label = fs.identifier(args.label)
    dirs = ["work"]
    roles = {}
    with fs.directory(project, ["work"]) as work:
        for path, is_dir in fs.walk(work, "work"):
            if is_dir:
                dirs.append(path)
            else:
                roles[path] = role_for(path)
    for path in ("work/recipe.json", "work/credits.md"):
        if path not in roles:
            raise fs.Problem("missing_input", path)
    for path in ("work/references", "work/src"):
        if path not in dirs:
            raise fs.Problem("missing_input", path)
    for role, paths in (("deliverable", args.deliverable), ("evidence", args.evidence)):
        for path in paths:
            if fs.parts(path)[0] != "scratch" or path in roles:
                raise fs.Problem("invalid_selection", path)
            with fs.regular(project, path):
                pass
            roles[path] = role
    if args.provenance is not None:
        if args.provenance not in roles or not args.provenance.startswith("work/src/"):
            raise fs.Problem("invalid_provenance_path", args.provenance)
        provenance(fs.read_json(project, args.provenance))

    fs.reserve(saved, label)
    with fs.directory(saved, [label]) as dest:
        for path in dirs:
            ensure_dirs(dest, fs.parts(path))
        files = []
        for path, role in sorted(roles.items()):
            *parents, name = fs.parts(path)
            ensure_dirs(dest, parents)
            with fs.regular(project, path) as source, fs.directory(dest, parents) as parent:
                with fs.create(parent, name) as out:
                    size, sha = fs.digest(source, out)
            files.append(dict(path=path, role=role, size=size, sha256=sha))
        declared = provenance(fs.read_json(dest, args.provenance)) if args.provenance else None
        fs.publish(dest, "revision.json", dict(format="globberator.revision", version=1,
                   project=args.id, label=label, saved_with=runtime, provenance=declared, files=files))
    return {"label": label, "manifest": f"saved/{label}/revision.json"}


def inventory(record, label, project_id):
    if (not isinstance(record, dict) or record.get("format") != "globberator.revision"
            or type(record.get("version")) is not int or record["version"] != 1
            or record.get("label") != label or record.get("project") != project_id
            or not isinstance(record.get("files"), list)):
        raise fs.Problem("invalid_inventory", "revision.json")
    files = {}
    for entry in record["files"]:
        if not isinstance(entry, dict):
            raise fs.Problem("invalid_inventory", "revision.json")
        path = entry.get("path")
        parts = fs.parts(path)
        role = entry.get("role")
        if (len(parts) < 2 or parts[0] not in ("work", "scratch") or path in files
                or (parts[0] == "work" and role != role_for(path))
                or (parts[0] == "scratch" and role not in ("deliverable", "evidence"))
                or type(entry.get("size")) is not int or entry["size"] < 0
                or not isinstance(entry.get("sha256"), str)
                or not re.fullmatch("[0-9a-f]{64}", entry["sha256"])):
            raise fs.Problem("invalid_inventory", path)
        files[path] = entry
    if not {"work/recipe.json", "work/credits.md"} <= files.keys():
        raise fs.Problem("invalid_inventory", "revision.json")
    return files


def inspect(saved, label, project_id, verify):
    row = dict(label=label, integrity="unverified", manifest=f"saved/{label}/revision.json")
    try:
        fs.identifier(label)
        with fs.directory(saved, [label]) as fd:
            try:
                record = fs.read_json(fd, "revision.json")
            except FileNotFoundError:
                row["integrity"] = "incomplete"
                return row
            files = inventory(record, label, project_id)
            declared = record["provenance"]
            row["provenance"] = provenance(declared) if declared is not None else None
            row["deliverables"] = [path for path, entry in files.items() if entry["role"] == "deliverable"]
            if verify:
                actual = {path for path, is_dir in fs.walk(fd) if not is_dir}
                changes = actual.symmetric_difference(set(files) | {"revision.json"})
                if changes:
                    raise fs.Problem("inventory_difference", sorted(changes)[0])
                for path, entry in files.items():
                    with fs.regular(fd, path) as file:
                        if fs.digest(file) != (entry["size"], entry["sha256"]):
                            raise fs.Problem("hash_mismatch", path)
                row["integrity"] = "verified"
    except (OSError, ValueError, KeyError, TypeError) as exc:
        row.update(integrity="mismatch", detail=str(exc))
    return row
