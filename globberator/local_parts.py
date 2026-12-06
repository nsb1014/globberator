"""Local parts: part geometry authored beside a recipe.

`pf part STOCK --edit-geometry ID --out DIR` writes DIR/local_parts/ID.py: the stock part's generator
and controls, ready to edit (`--blank` starts from a placeholder body instead). Library files are never changed. Every pf command that reads a recipe,
shape or .blend file loads the `local_parts/` folder in that file's directory or any directory above
it (the nearest copy of an id wins), so the copy can be described, previewed, attached, reviewed and built like a stock part. The
copy keeps the stock part's mount, bones and motion data; edit only the geometry and controls.
"""
import copy
import functools
import hashlib
import importlib.util
import inspect
import re
import textwrap
from pathlib import Path

from . import catalog

FOLDER = "local_parts"
LOADED = {}     # id -> resolved file path


def _folders(path):
    path = Path(path).resolve()
    start = path if path.is_dir() else path.parent
    for directory in (start, *start.parents):
        folder = directory / FOLDER
        if folder.is_dir():
            yield folder


def load_near(*paths):
    """Load every local part found beside or above the given files. Returns the loaded ids."""
    found = []
    for value in paths:
        if not isinstance(value, str) or value.lstrip().startswith(("[", "{")) or not Path(value).exists():
            continue
        for folder in _folders(value):
            for file in sorted(folder.glob("*.py")):
                if file.stem not in LOADED:      # the nearest folder's copy wins
                    found.append(load_file(file))
    return found


def load_file(file):
    file = Path(file).resolve()
    if any(path == file for path in LOADED.values()):
        return next(pid for pid, path in LOADED.items() if path == file)
    spec = importlib.util.spec_from_file_location("globberator_local_" + file.stem, file)
    module = importlib.util.module_from_spec(spec)
    import sys
    writes, sys.dont_write_bytecode = sys.dont_write_bytecode, True    # keep local_parts/ clean
    try:
        spec.loader.exec_module(module)
    finally:
        sys.dont_write_bytecode = writes
    info = getattr(module, "PART", None)
    if not isinstance(info, dict) or not callable(getattr(module, "build", None)):
        raise ValueError(f"{file}: a local part defines PART = {{...}} and build(g, p)")
    pid, like = info.get("id"), catalog.get(info.get("like"))
    if pid != file.stem:
        raise ValueError(f"{file}: PART id must match the file name ({file.stem})")
    if like is None:
        raise ValueError(f"{file}: unknown stock part {info.get('like')!r} in PART['like']")
    if pid in catalog.BY_ID:
        where = LOADED.get(pid)
        raise ValueError(f"{file}: id {pid} is already used by " + (str(where) if where else "a library part"))
    part = copy.copy(like)
    part.id = pid
    part.build_fn = module.build
    part.desc = info.get("description", like.desc)
    part.params = {name: tuple(value) for name, value in info.get("params", like.params).items()}
    part.local = str(file)
    regions = info.get("regions")
    if regions is not None:
        if not isinstance(regions, dict) or not all(v in ("field", "metaball", "deformable", "rigid") for v in regions.values()):
            raise ValueError(f"{file}: PART['regions'] maps slots to field, metaball, deformable or rigid")
        part.local_regions = dict(regions)
    catalog.BY_ID[pid] = part
    catalog.PARTS.append(part)
    catalog.SOURCE[pid] = catalog.source(like.id)
    LOADED[pid] = file
    return pid


def forget(pid):
    """Unregister a loaded local part (tests)."""
    part = catalog.BY_ID.pop(pid)
    catalog.PARTS.remove(part)
    catalog.SOURCE.pop(pid, None)
    LOADED.pop(pid, None)


def used(recipe):
    """Local part ids a recipe or shape uses."""
    ids = set()
    for item in [recipe] + list(recipe.get("parts", [])) + list(recipe.get("limbs", [])):
        if isinstance(item, dict):
            ids.update(str(item.get(key)) for key in ("part", "tip", "family") if item.get(key))
    return sorted(ids & set(LOADED))


def digest(recipe):
    """Hash of the local part files a recipe uses ('' when it uses none)."""
    ids = used(recipe)
    if not ids:
        return ""
    h = hashlib.sha256()
    for pid in ids:
        h.update(pid.encode() + b"\0" + LOADED[pid].read_bytes() + b"\0")
    return h.hexdigest()


def ship(recipe, out):
    """Copy the local part files a recipe uses into OUT/local_parts, so the outputs rebuild."""
    import shutil
    copies = []
    for pid in used(recipe):
        target = Path(out).resolve() / FOLDER / LOADED[pid].name
        target.parent.mkdir(parents=True, exist_ok=True)
        if target != LOADED[pid]:
            shutil.copy2(LOADED[pid], target)
        copies.append(str(target))
    return copies


def scaffold(stock_id, new_id, blank=False):
    """Source text for a local copy of a stock part."""
    stock = catalog.get(stock_id)
    if stock is None:
        raise ValueError(f"unknown part {stock_id}; find one with pf search")
    if not re.fullmatch(r"[a-z][a-z0-9_]*", new_id or ""):
        raise ValueError("--id must be lowercase letters, digits and underscores, starting with a letter")
    if new_id in catalog.BY_ID:
        raise ValueError(f"id {new_id} is already used; choose a build-specific id")
    fn = stock.build_fn
    target = fn.func if isinstance(fn, functools.partial) else fn
    module = target.__module__
    source = inspect.getsource(target)
    params = {name: list(value) for name, value in stock.params.items()}
    head = [
        f'"""Local copy of {stock_id}: {stock.desc}',
        "",
        f"Copied from {module.replace('.', '/')}.py. Edit build() and PART here; the library file",
        "is unchanged. The copy keeps the stock part's mount, bones and motion data.",
        '"""',
        f"from {module.rsplit('.', 1)[0]} import {module.rsplit('.', 1)[1]} as _stock",
        "",
        "# The stock module's helpers and imports, so the copied generator runs unchanged.",
        'globals().update({k: v for k, v in vars(_stock).items() if not k.startswith("__")})',
        "",
        f"PART = {{",
        f'    "id": {new_id!r},',
        f'    "like": {stock_id!r},',
        f'    "description": {stock.desc!r},',
        f'    "params": {params!r},   # name: [min, max, default]',
        "}",
        "",
    ]
    copied = "<locals>" not in target.__qualname__ and not isinstance(fn, functools.partial)
    if blank:
        reference = "\n".join("# " + line for line in textwrap.dedent(source).splitlines())
        body = ("# A placeholder body. Replace it with your geometry, in the same local frame as the stock\n"
                f"# part it mounts like ({stock_id}, shown below for its coordinates, slots and finish).\n"
                "# g.oval(centre, radii), g.loft(points, radii), g.tube(points, radii), g.slab(outline, n, thickness)\n"
                "# and g.leaf(outline, n, thickness) add primitives; see globberator/kit.py (Piece).\n"
                f"{reference}\n\n\n"
                "def build(g, p):\n"
                "    s = p.get(\"size\", 1.0)\n"
                "    g.slot(\"skin\")\n"
                "    g.oval((0, 0, .03 * s), (.03 * s, .02 * s, .05 * s))\n")
    elif copied:
        body = re.sub(r"^(\s*)def\s+\w+\s*\(", r"\1def build(", textwrap.dedent(source), count=1, flags=re.M)
    else:
        reference = "\n".join("# " + line for line in textwrap.dedent(source).splitlines())
        body = ("# The stock generator is built from shared code (shown below for reference).\n"
                "# build() calls it; add, move or replace primitives after the call.\n"
                f"{reference}\n\n"
                "from globberator import catalog as _catalog\n"
                f"_stock_build = _catalog.get({stock_id!r}).build_fn\n\n\n"
                "def build(g, p):\n"
                "    _stock_build(g, p)\n")
    return "\n".join(head) + "\n" + body

