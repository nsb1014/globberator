"""Verify the copied engine and reviewed local changes using only the checkout."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1] / "rust"
GENERATED = {"target", "out", "tools/node_modules"}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def tracked_files(root):
    """In a Git checkout, restrict addition checks to the index."""
    if not (root.parent / ".git").exists():
        return None
    try:
        paths = subprocess.check_output(["git", "ls-files", "--cached", "-z", "--", "."],
                                        cwd=root, stderr=subprocess.DEVNULL)
    except (OSError, subprocess.CalledProcessError):
        return None
    return {os.fsdecode(path) for path in paths.split(b"\0") if path}


def check(root, *, strict=False):
    manifest = json.loads((root / "snapshot.json").read_text(encoding="utf-8"))
    expected = dict(manifest["upstream_sha256"])
    expected.update(manifest["local_sha256"])
    # The pinned library lock already indexes every asset in the catalog.
    lock = root / "library/LOCK.json"
    if not lock.is_file() or digest(lock) != expected["library/LOCK.json"]:
        return ["missing or modified library/LOCK.json"]
    for name, sha in json.loads(lock.read_text(encoding="utf-8")).items():
        expected["library/" + name] = sha

    tracked = None if strict else tracked_files(root)
    problems = []
    for folder, dirs, files in os.walk(root):
        parent = Path(folder).relative_to(root)
        dirs[:] = [d for d in dirs if (parent / d).as_posix() not in GENERATED
                   and d not in {"__pycache__", ".globberator"}]
        for filename in files:
            key = (parent / filename).as_posix()
            if key == "snapshot.json" or key.endswith(".log"):
                continue
            sha = expected.pop(key, None)
            if sha is None:
                if tracked is None or key in tracked:
                    problems.append("added " + key)
            elif (root / key).is_symlink() or digest(root / key) != sha:
                problems.append("modified " + key)
    problems.extend("missing " + key for key in expected)
    return sorted(problems)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--strict", action="store_true",
                        help="also flag untracked additions (automatic outside a Git checkout)")
    errors = check(ROOT, strict=parser.parse_args().strict)
    if errors:
        print("\n".join(errors), file=sys.stderr)
        sys.exit(1)
    print("Rust snapshot and reviewed local changes match")
