"""Scaffold and inspect explicitly selected creature workspaces."""
import json
import os
from pathlib import Path
import re
import subprocess

from . import bl_info, recipe, review, revisions
from . import workspace_fs as fs

ROOT = Path(__file__).resolve().parents[1]
MARKER = ".globberator-workspace.json"
DIRS = ("work", "work/references", "work/src", "saved", "scratch")
VIEWS = {"front", "side", "threequarter", "head"}


def runtime():
    import bpy
    def git(*args):
        return subprocess.check_output(["git", "-C", str(ROOT), *args], stderr=subprocess.DEVNULL,
                                       timeout=5, text=True).strip()
    commit = dirty = None
    if (ROOT / ".git").exists():
        try:
            commit = git("rev-parse", "HEAD")
            dirty = bool(git("status", "--porcelain"))
        except (OSError, subprocess.SubprocessError):
            pass
    return dict(framework=".".join(map(str, bl_info["version"])), commit=commit, dirty=dirty,
                blender=bpy.app.version_string)


def marker(fd, name, kind):
    record = fs.read_json(fd, name)
    if (not isinstance(record, dict) or record.get("format") != "globberator." + kind
            or type(record.get("version")) is not int or record["version"] != 1):
        raise fs.Problem("unsupported_manifest", name)
    return record


def init(fd):
    if os.listdir(fd):
        marker(fd, MARKER, "workspace")
        with fs.directory(fd, ["projects"]):
            return {}
    fs.reserve(fd, "projects")
    fs.publish(fd, MARKER, dict(format="globberator.workspace", version=1))
    return {}


def new(parent, name):
    model = recipe.default_recipe()
    model["name"] = name
    guide = (ROOT / "globberator/data/project-AGENTS.md").read_bytes()
    created = runtime()
    fs.reserve(parent, name)
    with fs.directory(parent, [name]) as project:
        for path in DIRS:
            *parts, child = path.split("/")
            with fs.directory(project, parts) as fd:
                fs.reserve(fd, child)
        with fs.directory(project, ["work"]) as work:
            with fs.create(work, "recipe.json") as file:
                file.write(recipe.to_json(recipe.normalize(model)[0]).encode())
            with fs.create(work, "credits.md") as file:
                file.write(b"# References and credits\n")
        with fs.create(project, "AGENTS.md") as file:
            file.write(guide)
        fs.publish(project, "project.json", dict(format="globberator.project", version=1,
                                                id=name, created_with=created))
    return dict(project=f"projects/{name}", recipe="work/recipe.json")


def review_state(project, signature):
    base = "scratch/review/"
    try:
        record = fs.read_json(project, base + "review.json")
    except FileNotFoundError:
        return "absent", "absent"
    except (ValueError, OSError):
        return "malformed", "malformed"
    if not isinstance(record, dict):
        return "malformed", "malformed"
    digest = record.get("recipe_hash")
    if (type(record.get("accepted")) is not bool or not isinstance(digest, str)
            or not re.fullmatch("[0-9a-f]{64}", digest)):
        accepted = "malformed"
    elif signature is None:
        accepted = "uncheckable"
    elif digest != signature:
        accepted = "stale"
    else:
        accepted = "accepted" if record["accepted"] else "pending"

    views = record.get("views")
    if (not isinstance(views, list) or not all(fs.portable(v) for v in views)
            or len(set(views)) != len(views) or type(record.get("renders_complete", True)) is not bool):
        return accepted, "malformed"
    if not VIEWS.issubset(views) or record.get("renders_complete") is False:
        return accepted, "incomplete"
    images = "complete"
    for view in views:
        try:
            with fs.regular(project, base + view + ".png") as image:
                if not image.read(1):
                    images = "incomplete"
        except FileNotFoundError:
            images = "incomplete"
        except (ValueError, OSError):
            return accepted, "malformed"
    return accepted, images


def status(project, manifest, args):
    findings = []
    def flag(code, path, severity="error"):
        findings.append(dict(code=code, path=path, severity=severity))
    for path in DIRS:
        try:
            with fs.directory(project, path.split("/")):
                pass
        except FileNotFoundError:
            flag("missing_directory", path, "warning" if path == "scratch" else "error")
        except (OSError, ValueError):
            flag("unsafe_directory", path)
    for path in ("AGENTS.md", "work/credits.md"):
        try:
            with fs.regular(project, path):
                pass
        except (OSError, ValueError):
            flag("missing_or_invalid_file", path)
    path = "work/recipe.json"
    signature = None
    warnings = []
    try:
        model = fs.read_json(project, path)
        if (not isinstance(model, dict) or model.get("format") != recipe.FORMAT
                or type(model.get("version")) is not int or not 1 <= model["version"] <= recipe.VERSION):
            raise fs.Problem("invalid_recipe", path)
        name = model.get("name")
        if not isinstance(name, str) or not name.strip() or not fs.portable(name.lower().replace(" ", "_")):
            flag("unsafe_export_name", path)
        _, warnings = recipe.normalize(model)
        signature = review.signature(model)
    except (ValueError, TypeError, OSError, KeyError, OverflowError, AttributeError, IndexError):
        flag("invalid_recipe", path)
    accepted, images = review_state(project, signature)
    if accepted not in ("accepted", "absent"):
        flag("review_" + accepted, "scratch/review/review.json", "warning")
    if images in ("incomplete", "malformed"):
        flag("review_images_" + images, "scratch/review", "warning")
    requested = {fs.identifier(label) for label in args.verify}
    rows = []
    try:
        with fs.directory(project, ["saved"]) as saved:
            labels = sorted(os.listdir(saved))
            for label in labels:
                row = revisions.inspect(saved, label, args.id, label in requested)
                rows.append(row)
                if row["integrity"] in ("incomplete", "mismatch"):
                    flag("revision_" + row["integrity"], "saved/" + label,
                         "error" if label in requested else "warning")
            for missing in sorted(requested.difference(labels)):
                flag("missing_revision", "saved/" + missing)
    except (OSError, ValueError):
        flag("unreadable_saved", "saved")
    health = "invalid" if any(f["severity"] == "error" for f in findings) else "ok"
    return dict(project_health=health, recipe=path, normalization_warnings=warnings,
                recipe_review=accepted, review_images=images, revisions=rows, findings=findings,
                created_with=manifest["created_with"], current_runtime=runtime())


def operation(fd, args):
    if args.cmd == "workspace":
        return init(fd)
    fs.identifier(args.id)
    marker(fd, MARKER, "workspace")
    with fs.directory(fd, ["projects"]) as projects:
        if args.action == "new":
            return new(projects, args.id)
        with fs.directory(projects, [args.id]) as project:
            manifest = marker(project, "project.json", "project")
            if manifest.get("id") != args.id or not isinstance(manifest.get("created_with"), dict):
                raise fs.Problem("invalid_project_manifest", "project.json")
            if args.action == "status":
                return status(project, manifest, args)
            with fs.directory(project, ["saved"]) as saved:
                return revisions.save(project, saved, args, runtime())


def run(args):
    result = dict(format="globberator.result", version=1, operation=f"{args.cmd} {args.action}")
    selected = args.workspace if args.workspace is not None else os.environ.get("GLOBBERATOR_WORKSPACE")
    try:
        with fs.workspace(selected, ROOT, args.cmd == "workspace") as fd:
            result.update(operation(fd, args))
        code = int(result.get("project_health") == "invalid")
    except (OSError, ValueError) as exc:
        result["findings"] = [dict(code=getattr(exc, "code", "filesystem_or_input_error"),
                                   path=getattr(exc, "path", getattr(exc, "filename", "") or "."),
                                   detail=str(exc))]
        code = 1
    print("GLOBBERATOR_RESULT " + json.dumps(result, sort_keys=True))
    return code


def commands(sub):
    for group, actions in (("workspace", ("init",)), ("project", ("new", "status", "save"))):
        parser = sub.add_parser(group, help="manage an external creature " + group)
        leaves = parser.add_subparsers(dest="action", required=True)
        for action in actions:
            leaf = leaves.add_parser(action)
            leaf.add_argument("--workspace", help="absolute root (default: GLOBBERATOR_WORKSPACE)")
            if group == "project":
                leaf.add_argument("id")
            if action == "status":
                leaf.add_argument("--verify", action="append", default=[], metavar="LABEL")
            if action == "save":
                leaf.add_argument("label")
                for flag in ("deliverable", "evidence"):
                    leaf.add_argument("--" + flag, action="append", default=[], metavar="scratch/FILE")
                leaf.add_argument("--provenance", metavar="work/src/FILE")
