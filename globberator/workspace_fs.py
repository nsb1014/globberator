"""Create-only POSIX operations for a local, user-controlled workspace."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import stat
from uuid import uuid4


class Problem(ValueError):
    def __init__(self, code, path):
        self.code, self.path = code, str(path)
        super().__init__(f"{code}: {path}")


def portable(name):
    return (isinstance(name, str) and name not in {"", ".", ".."}
            and not re.search(r'[<>:"/\\|?*\x00-\x1f\x7f]', name)
            and not name.endswith((" ", "."))
            and not re.fullmatch(r"(?i:con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³])",
                                 name.split(".")[0].rstrip(" ")))


def identifier(name):
    if not portable(name) or not re.fullmatch("[a-z0-9][a-z0-9-]{0,62}", name):
        raise Problem("invalid_id", name)
    return name


def parts(path):
    if not isinstance(path, str) or not all(portable(s) for s in path.split("/")):
        raise Problem("unsafe_path", path)
    return path.split("/")


def spelling(fd, name):
    matches = [n for n in os.listdir(fd) if n.casefold() == name.casefold()]
    if matches and matches != [name]:
        raise Problem("case_collision", name)


@contextmanager
def directory(fd, names, *, managed=True):
    current = os.dup(fd)
    try:
        for name in names:
            if managed:
                spelling(current, name)
            child = os.open(name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=current)
            os.close(current)
            current = child
        yield current
    finally:
        os.close(current)


@contextmanager
def workspace(value, framework, init):
    if os.name != "posix" or not hasattr(os, "O_NOFOLLOW"):
        raise Problem("unsupported_filesystem", ".")
    path = Path(value or "")
    if not path.is_absolute() or ".." in path.parts:
        raise Problem("absolute_workspace_required", value or "")
    path = Path("/", *path.parts[1:])
    if path == Path("/") or path.is_relative_to(framework) or framework.is_relative_to(path):
        raise Problem("overlapping_workspace", path)
    root = os.open("/", os.O_RDONLY | os.O_DIRECTORY)
    try:
        with directory(root, path.parts[1:-1], managed=False) as parent:
            spelling(parent, path.name)
            if init:
                try:
                    os.mkdir(path.name, 0o700, dir_fd=parent)
                except FileExistsError:
                    pass
            with directory(parent, [path.name]) as fd:
                yield fd
    finally:
        os.close(root)


def reserve(fd, name):
    spelling(fd, name)
    os.mkdir(name, 0o700, dir_fd=fd)


@contextmanager
def regular(fd, path):
    *parents, name = parts(path)
    with directory(fd, parents) as parent:
        spelling(parent, name)
        if not stat.S_ISREG(os.stat(name, dir_fd=parent, follow_symlinks=False).st_mode):
            raise Problem("regular_file_required", path)
        flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
        with os.fdopen(os.open(name, flags, dir_fd=parent), "rb") as file:
            if not stat.S_ISREG(os.fstat(file.fileno()).st_mode):
                raise Problem("regular_file_required", path)
            yield file


def create(fd, name):
    spelling(fd, name)
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
    return os.fdopen(os.open(name, flags, 0o600, dir_fd=fd), "wb")


def read_json(fd, path):
    with regular(fd, path) as file:
        return json.load(file)


def publish(fd, name, value):
    # Only a fully written manifest can become visible at the final name.
    tmp = ".pending-" + uuid4().hex
    with create(fd, tmp) as file:
        file.write((json.dumps(value, indent=2) + "\n").encode())
    spelling(fd, name)
    os.link(tmp, name, src_dir_fd=fd, dst_dir_fd=fd, follow_symlinks=False)
    os.unlink(tmp, dir_fd=fd)


def walk(fd, prefix=""):
    names = sorted(os.listdir(fd))
    if len({n.casefold() for n in names}) != len(names):
        raise Problem("case_collision", prefix)
    for name in names:
        path = f"{prefix}/{name}" if prefix else name
        if not portable(name):
            raise Problem("unsafe_path", path)
        mode = os.stat(name, dir_fd=fd, follow_symlinks=False).st_mode
        if stat.S_ISDIR(mode):
            yield path, True
            with directory(fd, [name]) as child:
                yield from walk(child, path)
        elif stat.S_ISREG(mode):
            yield path, False
        else:
            raise Problem("regular_file_required", path)


def digest(source, dest=None):
    sha = hashlib.sha256()
    size = 0
    while block := source.read(1024 * 1024):
        sha.update(block)
        size += len(block)
        if dest is not None:
            dest.write(block)
    return size, sha.hexdigest()
