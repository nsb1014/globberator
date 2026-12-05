"""Ordinary path checks for a trusted, single-user workspace."""
import json
from pathlib import Path
import re


class Problem(ValueError):
    def __init__(self, code, path, hint=None):
        self.code, self.path = code, str(path)
        super().__init__(f"{code}: {path}" + (f". {hint}" if hint else ""))


def portable(name):
    return (isinstance(name, str) and name not in {"", ".", "..", ".git"}
            and not re.search(r'[<>:"/\\|?*\x00-\x1f\x7f]', name)
            and not name.endswith((" ", "."))
            and not re.fullmatch(r"(?i:con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³])",
                                 name.split(".")[0].rstrip(" ")))


def identifier(name):
    if not portable(name) or not re.fullmatch("[a-z0-9][a-z0-9-]{0,62}", name):
        raise Problem("invalid_id", name)
    return name


def checked(root, relative):
    path = root
    for name in str(relative).split("/"):
        if not portable(name) or name.casefold() == ".git":
            raise Problem("unsafe_path", relative)
        path = path / name
        if path.is_symlink() or path.resolve() != root.resolve() / path.relative_to(root):
            raise Problem("linked_path", relative)
    return path


def workspace(value, framework, init):
    path = Path(value or "")
    if not path.is_absolute() or ".." in path.parts:
        raise Problem("absolute_workspace_required", value or "")
    if path.resolve() != path:
        raise Problem("linked_workspace", path, f"use the resolved path {path.resolve()}")
    if path.is_relative_to(framework) or framework.is_relative_to(path):
        raise Problem("overlapping_workspace", path)
    if init:
        path.mkdir(exist_ok=True)
    return path


def files(root, relative):
    path = checked(root, relative)
    if path.is_dir():
        for child in sorted(path.iterdir()):
            yield from files(root, child.relative_to(root).as_posix())
    elif path.is_file():
        yield relative
    else:
        raise Problem("regular_file_required", relative)


def read_json(root, relative):
    return json.loads(checked(root, relative).read_text(encoding="utf-8"))


def publish(path, value):
    with path.open("x", encoding="utf-8") as file:
        json.dump(value, file, indent=2)
        file.write("\n")
