"""Documentation drift checks. Runs without Blender: python3 tests/docs_check.py

- Relative Markdown links and #anchors resolve.
- Every `pf SUBCOMMAND` named in the agent docs exists in the CLI parser.
- Every expectations or rig-check key documented in docs/checks.md is read (get, [] or in) by a checking module.
- Every module attribute the guides name (baker.FPS, export.export, ...) is defined.
"""
import ast
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PKG = ROOT / "globberator"
AGENT_DOCS = ["AGENTS.md", "README.md", "tests/README.md", "globberator/data/project-AGENTS.md",
              "animation_library/README.md", *(str(p.relative_to(ROOT)) for p in sorted((ROOT / "docs").glob("*.md")))]
API_DOCS = ["docs/custom-motion.md", "docs/checks.md"]


def _markdown_files():
    return [p for p in ROOT.rglob("*.md") if ".git" not in p.parts]


def _slug(heading):
    text = re.sub(r"[`*_]", "", heading.strip().lower())
    return re.sub(r"[^\w\s-]", "", text).replace(" ", "-")


def _anchors(path, cache={}):
    if path not in cache:
        cache[path] = {_slug(m) for m in re.findall(r"^#+ (.+)$", path.read_text(encoding="utf-8"), re.M)}
    return cache[path]


def broken_links():
    problems = []
    for path in _markdown_files():
        text = re.sub(r"```.*?```", "", path.read_text(encoding="utf-8"), flags=re.S)
        for target, anchor in re.findall(r"\]\(([^)\s#]*)(#[^)\s]+)?\)", text):
            if re.match(r"[a-z]+:", target):
                continue
            resolved = (path.parent / target).resolve() if target else path
            where = f"{path.relative_to(ROOT)} -> {target}{anchor}"
            if not resolved.exists():
                problems.append("missing " + where)
            elif anchor and resolved.suffix == ".md" and anchor[1:] not in _anchors(resolved):
                problems.append("anchor " + where)
    return problems


def cli_commands():
    """{command: {subcommands}} from add_parser calls, without importing bpy."""
    commands = {}
    tree = ast.parse((PKG / "cli.py").read_text(encoding="utf-8"))
    for node in ast.walk(tree):
        if isinstance(node, ast.Call) and getattr(node.func, "attr", "") == "add_parser" and node.args:
            arg = node.args[0]
            if isinstance(arg, ast.Constant) and isinstance(node.func.value, ast.Name):
                if node.func.value.id == "sub":
                    commands.setdefault(arg.value, set())
                elif node.func.value.id == "animation":
                    commands.setdefault("animations", set()).add(arg.value)
        # Parsers registered in a loop: for name, ... in (("animate", ...), ("turntable", ...)):
        if isinstance(node, ast.For) and isinstance(node.iter, ast.Tuple):
            target = node.target.elts[0] if isinstance(node.target, ast.Tuple) else node.target
            registers = any(isinstance(n, ast.Call) and getattr(n.func, "attr", "") == "add_parser"
                            and n.args and isinstance(n.args[0], ast.Name) and n.args[0].id == getattr(target, "id", None)
                            for n in ast.walk(node))
            if registers:
                for item in node.iter.elts:
                    first = item.elts[0] if isinstance(item, ast.Tuple) else item
                    if isinstance(first, ast.Constant):
                        commands.setdefault(first.value, set())
    workspace = (PKG / "workspace.py").read_text(encoding="utf-8")
    for group, actions in re.findall(r'\("(workspace|project)", \(([^)]*)\)\)', workspace):
        commands[group] = set(re.findall(r'"(\w+)"', actions))
    return commands


def unknown_commands():
    commands = cli_commands()
    problems = []
    for name in AGENT_DOCS:
        text = (ROOT / name).read_text(encoding="utf-8")
        for command, sub in re.findall(r"(?<![\w/.-])pf(?:\.py)? ([a-z][\w-]*)(?: ([a-z][\w-]*))?", text):
            if command not in commands:
                problems.append(f"{name}: pf {command}")
            elif commands[command] and sub and sub not in commands[command]:
                problems.append(f"{name}: pf {command} {sub}")
    return problems


# Modules that read expectations and rig checks, and keys that are labels only.
READERS = ("deformation.py", "asset_audit.py", "pose_probes.py", "library_motion.py", "asset_validation.py")
ANNOTATIONS = {"reason"}


def _schema_keys(value, depth=0, parent=""):
    """Keys of an expectations or rig-check example, skipping user-chosen names
    (clip names at the top of an expectations file, section names under "sections")."""
    keys = set()
    if isinstance(value, dict):
        for key, child in value.items():
            if not (depth == 0 and isinstance(child, dict)) and parent != "sections":
                keys.add(key)
            keys |= _schema_keys(child, depth + 1, key)
    elif isinstance(value, list):
        for child in value:
            keys |= _schema_keys(child, depth + 1, parent)
    return keys


def unread_expectation_keys():
    import json
    text = (ROOT / "docs/checks.md").read_text(encoding="utf-8")
    section = text[text.index("## Expectations"):text.index("## Default tolerances")]
    keys = set()
    for block in re.findall(r"```json\n(.*?)```", section, re.S):
        keys |= _schema_keys(json.loads(block))
    for row in re.findall(r"^\| (.+?) \|", section, re.M):
        keys.update(re.findall(r"`(\w+)`", row))
    source = "\n".join((PKG / name).read_text(encoding="utf-8") for name in READERS)
    return sorted(k for k in keys - ANNOTATIONS
                  if not re.search(rf'(get\("{k}"|\["{k}"\]|"{k}" in )', source))


def _module_names(module):
    path = PKG / (module + ".py")
    names = set()
    for node in ast.parse(path.read_text(encoding="utf-8")).body:
        if isinstance(node, (ast.FunctionDef, ast.ClassDef)):
            names.add(node.name)
        elif isinstance(node, ast.Assign):
            names.update(t.id for t in node.targets if isinstance(t, ast.Name))
        elif isinstance(node, ast.ImportFrom):
            names.update(a.asname or a.name for a in node.names)
    return names


FILE_TYPES = {"json", "png", "blend", "glb", "md", "py"}   # review.json is a file, not review.json


def undefined_symbols():
    modules = {p.stem for p in PKG.glob("*.py")}
    problems = []
    for name in API_DOCS:
        text = (ROOT / name).read_text(encoding="utf-8")
        for module, attr in set(re.findall(r"(?<![\w/])(?:globberator\.)?(\w+)\.(\w+)(?=[(\s`\]),])", text)):
            if module in modules and attr not in FILE_TYPES and attr not in _module_names(module):
                problems.append(f"{name}: {module}.{attr}")
    return problems


CHECKS = {"links": broken_links, "pf commands": unknown_commands,
          "expectation keys": unread_expectation_keys, "API symbols": undefined_symbols}


def check(t):
    for label, probe in CHECKS.items():
        problems = probe()
        t.check(not problems, f"docs {label}: {problems[:5]}")


if __name__ == "__main__":
    failed = 0
    for label, probe in CHECKS.items():
        problems = probe()
        print(f"{label}: {'ok' if not problems else len(problems)}")
        for problem in problems:
            print("  -", problem)
        failed += bool(problems)
    sys.exit(1 if failed else 0)
