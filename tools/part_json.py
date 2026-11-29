"""Write or check the per-part JSON files in globberator/data/parts.

python3 tools/part_json.py --write     refresh generated fields, keep authored ones
python3 tools/part_json.py --check     list stale, missing or unwritten files
python3 tools/part_json.py --unused    list controls a part's builder never reads
python3 tools/part_json.py --import PATH copy reviewed authored text (a <id>.json file, or a folder of them)
                                       into the part files; it replaces what those parts have
"""
import json
import argparse
from pathlib import Path
import sys

import bpy  # noqa: F401  (provides mathutils)

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from globberator import catalog, finish, part_info  # noqa: E402


class Reads(dict):
    def __init__(self, *a):
        super().__init__(*a)
        self.read = set()

    def __getitem__(self, key):
        self.read.add(key)
        return super().__getitem__(key)

    def get(self, key, default=None):
        self.read.add(key)
        return super().get(key, default)


def unread(part):
    params = Reads(part.defaults())
    try:
        finish.part_regions(part, params)
        if part.preset:
            part.preset(params)
    finally:
        finish.clear_cache()
    return sorted(set(part.params) - params.read)


def import_text(file):
    """Copy authored fields from a reviewed text file; refuse incomplete or mismatched ones."""
    text = json.loads(file.read_text(encoding="utf-8"))
    info = part_info.load(file.stem)
    if info is None:
        return ["no such part"]
    problems = []
    if not isinstance(text.get("purpose"), str) or not text["purpose"].strip():
        problems.append("no purpose")
    if not isinstance(text.get("limits"), list) or not all(isinstance(x, str) for x in text["limits"]):
        problems.append("limits must be a list of strings")
    given = text.get("controls", {})
    if set(given) != set(info["controls"]):
        problems.append(f"controls differ: missing {sorted(set(info['controls']) - set(given))}, "
                        f"extra {sorted(set(given) - set(info['controls']))}")
    for name, fields in given.items():
        for key in part_info.AUTHORED_CONTROL:
            if not isinstance(fields.get(key), str) or not fields[key].strip():
                problems.append(f"{name}.{key} empty")
    if problems:
        return problems
    info["purpose"] = text["purpose"].strip()
    info["limits"] = [x.strip() for x in text["limits"] if x.strip()]
    for name, fields in given.items():
        for key in part_info.AUTHORED_CONTROL:
            info["controls"][name][key] = fields[key].strip()
    part_info.path(file.stem).write_text(part_info.dump(info), encoding="utf-8")
    return []


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--unused", action="store_true")
    ap.add_argument("--import", dest="source")
    a = ap.parse_args(sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else sys.argv[1:])
    if a.write:
        part_info.FOLDER.mkdir(parents=True, exist_ok=True)
        for part in catalog.PARTS:
            info = part_info.merge(part_info.generated(part), part_info.load(part.id))
            part_info.path(part.id).write_text(part_info.dump(info), encoding="utf-8")
        print(f"wrote {len(catalog.PARTS)} files to {part_info.FOLDER}")
    if a.source:
        # Import only what you pass: a reviewed file, or a folder of them. Re-importing an
        # old folder would overwrite corrections made in the part files since.
        source = Path(a.source)
        for file in sorted(source.glob("*.json")) if source.is_dir() else [source]:
            problems = import_text(file)
            print(file.stem, "imported" if not problems else "SKIPPED: " + "; ".join(problems))
    if a.check:
        problems = part_info.check()
        print("\n".join(problems) or "all part files current and written")
        return 1 if problems else 0
    if a.unused:
        for part in catalog.PARTS:
            missing = unread(part)
            if missing:
                print(part.id, missing)
    return 0


if __name__ == "__main__":
    sys.exit(main())
