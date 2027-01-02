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

    if not (rust_root / "viewer.html").is_file():
        raise SystemExit(
            "Missing generated viewer.html. From the repository root, run "
            "npm ci --prefix rust/tools && npm run viewer --prefix rust/tools, then rerun packaging from rust/."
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

        # Portable skills and optional plugin metadata are the same canonical
        # files as in the source tree, never a recursive directory copy.
        plugin = Path("plugins/globberator")
        skill_members = [plugin / ".claude-plugin/plugin.json"] + [
            plugin / "skills" / skill / "SKILL.md" for skill in (
                "globberator-shape", "globberator-rig", "globberator-animate",
                "globberator-match-reference", "globberator-review-fix",
            )
        ]
        for rel in skill_members:
            copy_regular(rust_root.parent / rel, root / rel, rust_root.parent)
            expected_members.add(rel.as_posix())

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
                    # Some crates are published without their text. The crate that brings one in keeps a copy, for that version.
                    for file in sorted(rust_root.glob(f"crates/*/licenses/{dest.name}/LICENSE*")):
                        copy_regular(file, dest / file.name, rust_root)
                        expected_members.add(f"licenses/{dest.name}/{file.name}")
                        copied += 1
                if copied == 0:
                    raise SystemExit(f"Missing license for {dest.name}. Put the project's own text in crates/CRATE/licenses/{dest.name}/")
                # libmimalloc-sys includes two identical upstream C-library notices
                # below c_src. Retain that copyright separately from the Rust wrapper.
                if package["name"] == "libmimalloc-sys":
                    if package["version"] != "0.1.49":
                        raise SystemExit("Review the mimalloc C license for this new version")
                    notice = pkg_dir / "c_src/mimalloc/v2/LICENSE"
                    copy_regular(notice, dest / "LICENSE-mimalloc-C", pkg_dir)
                    if hashlib.sha256((dest / "LICENSE-mimalloc-C").read_bytes()).hexdigest() != "82ade5d7d9b029044b5fbbc326207fc47c2d44ee4dd71e8a559c36d728217de9":
                        raise SystemExit("Unexpected mimalloc C license")
                    expected_members.add(f"licenses/{dest.name}/LICENSE-mimalloc-C")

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
