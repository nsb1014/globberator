"""Scaffold and inspect explicitly selected creature workspaces."""
import json
import os
from pathlib import Path
import re
import tempfile

from . import provenance, recipe, review, revisions
from . import workspace_fs as fs

ROOT = Path(__file__).resolve().parents[1]
MARKER = ".globberator-workspace.json"
DIRS = ("work", "work/references", "work/src", "saved", "scratch")
VIEWS = {"front", "side", "threequarter", "head"}


def marker(root, name, kind):
    record = fs.read_json(root, name)
    if (not isinstance(record, dict) or record.get("format") != "globberator." + kind
            or type(record.get("version")) is not int or record["version"] != 1):
        raise fs.Problem("unsupported_manifest", name)
    return record


def init(root):
    if any(root.iterdir()):
        marker(root, MARKER, "workspace")
        if not fs.checked(root, "projects").is_dir():
            raise fs.Problem("missing_directory", "projects")
    else:
        (root / "projects").mkdir()
        fs.publish(root / MARKER, dict(format="globberator.workspace", version=1))
    return {}


def new(project):
    project.mkdir()
    for name in DIRS:
        (project / name).mkdir()
    # Conventional home for per-action motion notes (docs/custom-motion.md). Not required
    # by status, so projects created before it existed stay valid.
    (project / "work/references/motion").mkdir()
    model = recipe.default_recipe()
    model["name"] = project.name
    recipe.save(recipe.normalize(model)[0], str(project / "work/recipe.json"))
    (project / "work/credits.md").write_text("# References and credits\n", encoding="utf-8")
    (project / "AGENTS.md").write_bytes((ROOT / "globberator/data/project-AGENTS.md").read_bytes())
    fs.publish(project / "project.json", dict(format="globberator.project", version=1,
                                              id=project.name, created_with=provenance.runtime()))
    return dict(project=f"projects/{project.name}", recipe="work/recipe.json")


def promote(project, path):
    if not path.startswith("scratch/"):
        raise fs.Problem("invalid_selection", path)
    model = fs.read_json(project, path)
    if not isinstance(model, dict) or model.get("format") != recipe.FORMAT:
        raise fs.Problem("invalid_recipe", path)
    recipe.normalize(model)
    target = fs.checked(project, "work/recipe.json")
    with tempfile.NamedTemporaryFile(dir=target.parent, delete=False) as tmp:
        tmp.write(fs.checked(project, path).read_bytes())
    os.replace(tmp.name, target)
    return dict(recipe="work/recipe.json")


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
    elif digest != signature or record.get("work_hash") != provenance.input_hash(project / "work"):
        accepted = "stale"
    elif record["accepted"] and (record.get("checks", {}).get("summary", {}).get("status") != "passed"
                                 or not review.checks_file_current(
                                     record, base.rstrip("/"),
                                     read=lambda rel: fs.checked(project, rel).read_bytes())):
        accepted = "stale"   # predates the coded checks, or its checks file changed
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
            image = fs.checked(project, base + view + ".png")
            if not image.is_file() or not image.stat().st_size:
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
            if not fs.checked(project, path).is_dir():
                raise FileNotFoundError(path)
        except FileNotFoundError:
            flag("missing_directory", path, "warning" if path == "scratch" else "error")
        except (OSError, ValueError):
            flag("unsafe_directory", path)
    for path in ("AGENTS.md", "work/credits.md"):
        try:
            if not fs.checked(project, path).is_file():
                raise FileNotFoundError(path)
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
    if any(f["path"] == "work/src" for f in findings):
        signature = None
    accepted, images = review_state(project, signature)
    if accepted not in ("accepted", "absent"):
        flag("review_" + accepted, "scratch/review/review.json", "warning")
    if images in ("incomplete", "malformed"):
        flag("review_images_" + images, "scratch/review", "warning")
    requested = {fs.identifier(label) for label in args.verify}
    rows = []
    try:
        labels = sorted(p.name for p in fs.checked(project, "saved").iterdir())
        for label in labels:
            path = "saved/" + fs.identifier(label)
            row = revisions.inspect(fs.checked(project, path), label in requested, args.id, label)
            row.update(label=label, manifest=path + "/revision.json")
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
                created_with=manifest["created_with"], current_runtime=provenance.runtime())


def operation(root, args):
    if args.cmd == "workspace":
        return init(root)
    fs.identifier(args.id)
    marker(root, MARKER, "workspace")
    project = fs.checked(root, "projects/" + args.id)
    if args.action == "new":
        return new(project)
    manifest = marker(project, "project.json", "project")
    if manifest.get("id") != args.id or not isinstance(manifest.get("created_with"), dict):
        raise fs.Problem("invalid_project_manifest", "project.json")
    if args.action == "status":
        return status(project, manifest, args)
    if args.action == "promote":
        return promote(project, args.path)
    return revisions.save(project, args)


def run(args):
    result = dict(format="globberator.result", version=1, operation=f"{args.cmd} {args.action}")
    try:
        if args.action == "verify":
            result.update(revisions.inspect(Path(args.folder), True))
            code = int(result["integrity"] != "verified")
        else:
            selected = args.workspace if args.workspace is not None else os.environ.get("GLOBBERATOR_WORKSPACE")
            root = fs.workspace(selected, ROOT, args.cmd == "workspace")
            result.update(operation(root, args))
            code = int(result.get("project_health") == "invalid")
    except (OSError, ValueError) as exc:
        result["findings"] = [dict(code=getattr(exc, "code", "filesystem_or_input_error"),
                                   path=getattr(exc, "path", getattr(exc, "filename", "") or "."),
                                   detail=str(exc))]
        code = 1
    result.update(status="ok" if code == 0 else "failed", exit_code=code)
    print("GLOBBERATOR_RESULT " + json.dumps(result, sort_keys=True))
    return code


ACTION_HELP = {
    "init": "create the workspace layout",
    "new": "create projects/ID with AGENTS.md, project.json and a seeded work/recipe.json",
    "status": "print one GLOBBERATOR_RESULT JSON line: health, recipe, review and saved revisions",
    "promote": "copy an inspected scratch recipe to work/recipe.json",
    "save": "snapshot work/ plus selected scratch files to saved/LABEL/ with a revision.json inventory",
    "verify": "check a copied saved folder against its revision.json",
}


def commands(sub):
    for group, actions in (("workspace", ("init",)), ("project", ("new", "status", "promote", "save", "verify"))):
        parser = sub.add_parser(group, help="manage an external creature " + group + " (docs/workspace.md)")
        leaves = parser.add_subparsers(dest="action", required=True)
        for action in actions:
            leaf = leaves.add_parser(action, help=ACTION_HELP[action])
            if action == "verify":
                leaf.add_argument("folder", help="self-contained saved folder")
                continue
            leaf.add_argument("--workspace", help="absolute root (default: GLOBBERATOR_WORKSPACE)")
            if group == "project":
                leaf.add_argument("id", help="lowercase project ID")
            if action == "status":
                leaf.add_argument("--verify", action="append", default=[], metavar="LABEL",
                                  help="also verify this saved label; repeatable. Exit 1 if missing or mismatched")
            if action == "promote":
                leaf.add_argument("path", metavar="scratch/RECIPE.json", help="recipe under the project's scratch/")
            if action == "save":
                leaf.add_argument("label", help="new lowercase label; each label can be used once")
                for flag, text in (("deliverable", "export to include, with its provenance"),
                                   ("evidence", "review images or reports to include")):
                    leaf.add_argument("--" + flag, action="append", default=[], metavar="scratch/PATH",
                                      help=text + "; a folder includes its contents; repeatable")
