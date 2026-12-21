"""Run from rust/ after cargo build --locked --release --target TARGET."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile

APPROVED_EXAMPLES = [
    "examples/beagle/recipe.json",
    "examples/beagle/study.json",
    "examples/moth/recipe.json",
    "examples/moth/study.json",
    "examples/ray/recipe.json",
    "examples/ray/study.json",
]


def ensure_no_symlink_in_tree(path: Path, root: Path) -> Path:
    cur = path
    root_resolved = root.resolve()
    while True:
        if cur.is_symlink():
            raise SystemExit(f"Refusing to package symlink: {cur}")
        if cur == root or cur.parent == cur:
            break
        cur = cur.parent
    resolved = path.resolve()
    if not resolved.is_relative_to(root_resolved):
        raise SystemExit(f"Refusing to package path outside {root_resolved}: {path} -> {resolved}")
    if not resolved.is_file():
        raise SystemExit(f"Expected regular file for packaging: {path}")
    return resolved


def copy_regular(src: Path, dst: Path, allowed_root: Path) -> None:
    ensure_no_symlink_in_tree(src, allowed_root)
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)


def archive_file_members(archive: Path, fmt: str) -> set[str]:
    if fmt == "gztar":
        with tarfile.open(archive, "r:gz") as tf:
            members = set()
            for m in tf.getmembers():
                if m.issym() or m.islnk():
                    raise SystemExit(f"Unexpected link in archive: {m.name}")
                if m.isfile():
                    members.add(m.name)
            return members
    if fmt == "zip":
        with zipfile.ZipFile(archive, "r") as zf:
            return {info.filename for info in zf.infolist() if not info.is_dir()}
    raise SystemExit(f"Unsupported archive format: {fmt}")


def main() -> None:
    rust_root = Path.cwd().resolve()
    target = sys.argv[1]
    platform, suffix, fmt = {
        "x86_64-unknown-linux-musl": ("linux-x64", "", "gztar"),
        "x86_64-unknown-linux-gnu": ("linux-gnu-x64", "", "gztar"),
        "x86_64-pc-windows-gnu": ("windows-x64", ".exe", "zip"),
    }[target]
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target
    ]))
    packages = metadata["packages"]
    version = next(p["version"] for p in packages if p["name"] == "gb-cli")
    name = f"globberator-v{version}-{platform}"
    target_dir = Path(metadata["target_directory"]).resolve()
    dist = target_dir / "dist"
    dist.mkdir(exist_ok=True)
    binary = "globberator" + suffix
    built = target_dir / target / "release" / binary
    if not built.is_file() or built.is_symlink():
        raise SystemExit(
            f"Missing exact target binary {built}; build with `cargo build --locked --release --target {target}` first"
        )

    expected_members: set[str] = set()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / name
        root.mkdir()

        shutil.copyfile(built, root / binary)
        (root / binary).chmod(0o755)
        expected_members.add(binary)

        for src_rel, dst_rel in [
            ("LICENSE", "LICENSE"),
            ("tools/cli-guide.md", "AGENTS.md"),
            ("viewer.html", "viewer.html"),
        ]:
            copy_regular(rust_root / src_rel, root / dst_rel, rust_root)
            expected_members.add(dst_rel)

        # Package only the explicit manifest of approved showcase files.
        for rel in APPROVED_EXAMPLES:
            copy_regular(rust_root / rel, root / rel, rust_root)
            expected_members.add(rel)

        # Package only locked library files + LOCK.json, verifying hashes and rejecting symlinks.
        src_library = rust_root / "library"
        lock_src = src_library / "LOCK.json"
        copy_regular(lock_src, root / "library/LOCK.json", rust_root)
        expected_members.add("library/LOCK.json")
        locked = json.loads(lock_src.read_text())
        hashes = {}
        for rel in sorted(locked):
            src_file = src_library / rel
            copy_regular(src_file, root / "library" / rel, src_library)
            hashes[rel] = hashlib.sha256((root / "library" / rel).read_bytes()).hexdigest()
            expected_members.add(f"library/{rel}")
        if hashes != locked:
            raise SystemExit("Packaged library differs from LOCK.json")

        for package in packages:
            if package["source"]:
                pkg_dir = Path(package["manifest_path"]).parent
                dest = root / "licenses" / (package["name"] + "-" + package["version"])
                dest.mkdir(parents=True)
                copied = 0
                for file in sorted(pkg_dir.glob("LICENSE*")):
                    if file.is_file() and not file.is_symlink():
                        shutil.copyfile(file, dest / file.name)
                        expected_members.add(f"licenses/{package['name']}-{package['version']}/{file.name}")
                        copied += 1
                if copied == 0:
                    raise SystemExit(f"Missing license for {dest.name}")

        archive = Path(shutil.make_archive(str(dist / name), fmt, tmp, name))
        actual = archive_file_members(archive, fmt)
        expected = {f"{name}/{m}" for m in expected_members}
        if actual != expected:
            extra = sorted(actual - expected)
            missing = sorted(expected - actual)
            raise SystemExit(f"Archive inventory mismatch: extra={extra} missing={missing}")
        print(archive)


if __name__ == "__main__":
    main()
